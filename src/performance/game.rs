use super::{adapter, fps, Luid};
use crate::i18n::tr;
use std::{
    path::Path,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows::{
    core::{w, BSTR, PCWSTR, PWSTR},
    Wdk::Graphics::Direct3D::*,
    Win32::{
        Foundation::{CloseHandle, HANDLE, LUID, WAIT_OBJECT_0},
        System::{
            Com::*,
            Memory::*,
            Registry::*,
            Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
            Variant::{VariantToDouble, VariantToString, VARIANT},
            Wmi::*,
        },
    },
};

// WDDM reports tenths of a degree. Query the same LUID as the load gauge.
fn gpu(id: Luid) -> Option<u32> {
    unsafe {
        let mut open = D3DKMT_OPENADAPTERFROMLUID {
            AdapterLuid: LUID {
                HighPart: id.0 as i32,
                LowPart: id.1,
            },
            hAdapter: 0,
        };
        D3DKMTOpenAdapterFromLuid(&mut open).ok().ok()?;
        let mut data = D3DKMT_ADAPTER_PERFDATA::default();
        let result = D3DKMTQueryAdapterInfo(&mut D3DKMT_QUERYADAPTERINFO {
            hAdapter: open.hAdapter,
            Type: KMTQAITYPE_ADAPTERPERFDATA,
            pPrivateDriverData: std::ptr::from_mut(&mut data).cast(),
            PrivateDriverDataSize: std::mem::size_of_val(&data) as u32,
        });
        let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER {
            hAdapter: open.hAdapter,
        });
        result.ok().ok()?;
        (1..=1500)
            .contains(&data.Temperature)
            .then_some((data.Temperature + 5) / 10)
    }
}

// MSI Afterburner SDK, MAHMSharedMemory.h v2. Never open the control mapping (MACM).
fn mahm_cpu(bytes: usize, now: u64, word: impl Fn(usize) -> u32) -> Option<(u32, u32)> {
    const LIVE: u32 = u32::from_be_bytes(*b"MAHM");
    const DATA: usize = 5 * 260;
    const CPU_TEMPERATURE: u32 = 0x80;
    if bytes < 32 || word(0) != LIVE || word(4) >> 16 != 2 {
        return None;
    }
    let (header, count, stride) = (word(8) as usize, word(12) as usize, word(16) as usize);
    let stamp = word(20);
    if header < 32
        || header % 4 != 0
        || stride < DATA + 24
        || stride % 4 != 0
        || count > 4096
        || count.checked_mul(stride)?.checked_add(header)? > bytes
        || now.checked_sub(stamp as u64)? >= super::THERMAL_TTL.as_secs()
    {
        return None;
    }
    let mut peak = None;
    for i in 0..count {
        let offset = header + i * stride + DATA;
        if word(offset + 20) == CPU_TEMPERATURE {
            let value = f32::from_bits(word(offset));
            if (1.0..=150.0).contains(&value) {
                peak = peak.max(Some(value.round() as u32));
            }
        }
    }
    if word(0) != LIVE || word(20) != stamp {
        return None;
    }
    peak.map(|t| (t, stamp))
}

// Open only for the duration of a sample. A persistent view could keep a stopped
// monitor's mapping alive and make old temperatures look current.
fn read_monitor<T>(
    name: PCWSTR,
    size: usize,
    parse: impl FnOnce(usize, &dyn Fn(usize) -> u32) -> Option<T>,
) -> Option<T> {
    unsafe {
        let file = OpenFileMappingW(FILE_MAP_READ.0, false, name).ok()?;
        let view = MapViewOfFile(file, FILE_MAP_READ, 0, 0, size);
        let _ = CloseHandle(file);
        if view.Value.is_null() {
            return None;
        }
        let mut info = MEMORY_BASIC_INFORMATION::default();
        let mut reading = None;
        if VirtualQuery(Some(view.Value), &mut info, std::mem::size_of_val(&info)) != 0
            && info.State == MEM_COMMIT
            && info.Protect == PAGE_READONLY
            && info.BaseAddress == view.Value
        {
            // A producer can update the mapping concurrently. Only read aligned fields inside the view.
            let bytes = if size == 0 {
                info.RegionSize
            } else {
                size.min(info.RegionSize)
            };
            reading = parse(bytes, &|offset| {
                if offset % 4 != 0 || offset / 4 >= bytes / 4 {
                    return 0;
                }
                view.Value
                    .cast::<u8>()
                    .add(offset)
                    .cast::<u32>()
                    .read_volatile()
            });
        }
        let _ = UnmapViewOfFile(view);
        reading
    }
}

fn afterburner(name: PCWSTR) -> Option<(u32, u32, Instant)> {
    let read_at = Instant::now();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    let (t, stamp) = read_monitor(name, 0, |bytes, word| mahm_cpu(bytes, now.as_secs(), word))?;
    let age = now.checked_sub(Duration::from_secs(stamp as u64))?;
    Some((t, stamp, read_at.checked_sub(age)?))
}

// ALCPU CoreTempSharedDataEx v2, 4-byte alignment. Single socket only.
// https://www.alcpu.com/CoreTemp/developers.html
const CT_CORES: usize = (256 + 128) * 4;
const CT_TEMPS: usize = CT_CORES + 8;
const CT_FLAGS: usize = CT_TEMPS + 256 * 4 + 4 * 4 + 100;
const CT_PREFIX: usize = CT_FLAGS + 8;
pub(super) const CORE_TEMP: &str = "Core Temp · núcleo mais quente";

fn core_temp_cpu(bytes: usize, word: &dyn Fn(usize) -> u32) -> Option<(u32, u64)> {
    use std::hash::{DefaultHasher, Hasher};
    if bytes < CT_PREFIX || word(CT_FLAGS + 4) != 2 || word(CT_CORES + 4) != 1 {
        return None;
    }
    let n = word(CT_CORES) as usize;
    let flags = word(CT_FLAGS);
    // Lower bytes are Fahrenheit and distance to TjMax. Never treat a delta as °C.
    if !(1..=256).contains(&n) || flags & 0xffff > 1 {
        return None;
    }
    let mut peak = 0;
    let mut sample = DefaultHasher::new();
    for i in 0..n {
        let raw = word(CT_TEMPS + i * 4);
        let t = f32::from_bits(raw);
        let c = if flags & 1 == 1 { (t - 32.) / 1.8 } else { t };
        if !(1.0..=150.).contains(&c) {
            return None;
        }
        peak = peak.max(c.round() as u32);
        sample.write_u32(raw);
        sample.write_u32(word(i * 4)); // core load
    }
    // No timestamp in v2. Include VID and clock so a steady temperature alone
    // doesn't expire a live sensor. An entirely unchanged block is ambiguous.
    sample.write_u32(word(CT_TEMPS + 256 * 4));
    sample.write_u32(word(CT_TEMPS + 256 * 4 + 4));
    Some((peak, sample.finish()))
}

#[derive(Default)]
struct CoreTemp {
    last: Option<(u64, Instant)>,
}

impl CoreTemp {
    fn read(&mut self, name: PCWSTR, now: Instant) -> Option<(u32, Instant)> {
        let reading = read_monitor(name, CT_PREFIX, |bytes, word| {
            let a = core_temp_cpu(bytes, word)?;
            (a == core_temp_cpu(bytes, word)?).then_some(a)
        });
        let Some((temp, sample)) = reading else {
            self.last = None;
            return None;
        };
        let at = self
            .last
            .filter(|(id, _)| *id == sample)
            .map_or(now, |(_, at)| at);
        self.last = Some((sample, at));
        (now.saturating_duration_since(at) < super::THERMAL_TTL).then_some((temp, at))
    }
}

// ACPI thermal zones do not identify the CPU package. Only use an explicit CPU sensor.
fn cpu_provider() -> Option<(IWbemServices, u32)> {
    unsafe {
        let locator: IWbemLocator =
            CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let none = BSTR::new();
        ["ROOT\\LibreHardwareMonitor", "ROOT\\OpenHardwareMonitor"]
            .into_iter()
            .find_map(|ns| {
                locator
                    .ConnectServer(&ns.into(), &none, &none, &none, 0, &none, None)
                    .ok()
                    .and_then(|p| cpu(&p).map(|t| (p, t)))
            })
    }
}
// The provider also labels "Distance to TjMax" as Temperature. It is not a reading.
fn cpu_sensor(name: &str) -> bool {
    matches!(name, "CPU Package" | "CPU Core" | "Core Max")
        || ["CPU Core #", "P-Core #", "E-Core #"].iter().any(|prefix| {
            name.strip_prefix(prefix)
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
}

// A hot core and the whole package are different measurements.
fn cpu_candidate(name: &str, t: f64) -> Option<(bool, u32)> {
    (cpu_sensor(name) && (1.0..=150.0).contains(&t))
        .then(|| (name == "CPU Package", t.round() as u32))
}

fn cpu(provider: &IWbemServices) -> Option<u32> {
    unsafe {
        let rows = provider
            .ExecQuery(
                &"WQL".into(),
                &"SELECT Name, Value FROM Sensor WHERE SensorType = 'Temperature'".into(),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
            .ok()?;
        let mut best = None;
        let start = Instant::now();
        for _ in 0..128 {
            let remaining = 100i32.saturating_sub(start.elapsed().as_millis() as i32);
            if remaining <= 0 {
                break;
            }
            let mut next = [None];
            let mut count = 0;
            rows.Next(remaining, &mut next, &mut count).ok().ok()?;
            let Some(row) = next[0].take() else { break };
            let mut name = VARIANT::default();
            let mut buf = [0u16; 64];
            let mut value = VARIANT::default();
            if row.Get(w!("Name"), 0, &mut name, None, None).is_err()
                || VariantToString(&name, &mut buf).is_err()
                || row.Get(w!("Value"), 0, &mut value, None, None).is_err()
            {
                continue;
            }
            if let Ok(t) = VariantToDouble(&value) {
                let name = String::from_utf16_lossy(&buf[..buf.iter().position(|b| *b == 0)?]);
                best = best.max(cpu_candidate(&name, t));
            }
        }
        best.map(|(_, t)| t)
    }
}
pub type Temps = [Option<u32>; 2];
#[derive(Default)]
pub(super) struct Sensors {
    pub(super) source: &'static str,
    core_temp: CoreTemp,
    mahm: Option<(u32, Instant)>,
    provider: Option<IWbemServices>,
    retry: Option<Instant>,
}
impl Sensors {
    pub(super) fn sample(&mut self, now: Instant, id: Option<Luid>) -> (Temps, Option<Instant>) {
        let gpu = id.and_then(gpu);
        self.source = tr("indisponível");
        if let Some((t, at)) = self.core_temp.read(w!("CoreTempMappingObjectEx"), now) {
            self.source = CORE_TEMP;
            return ([Some(t), gpu], Some(at));
        }
        if let Some((t, stamp, at)) = afterburner(w!("MAHMSharedMemory")) {
            self.source = "MSI Afterburner";
            // Reuse the very same Instant when the producer has not published a new sample.
            let at = self
                .mahm
                .filter(|(s, _)| *s == stamp)
                .map_or(at, |(_, old)| old);
            self.mahm = Some((stamp, at));
            return ([Some(t), gpu], Some(at));
        }
        if let Some(provider) = &self.provider {
            if let Some(t) = cpu(provider) {
                self.source = "WMI";
                return ([Some(t), gpu], None);
            }
            // A previously live provider vanished. Try the other one before backing off.
            self.provider = None;
            self.retry = None;
        }
        if self.retry.is_none_or(|t| now >= t) {
            self.retry = Some(now + Duration::from_secs(60));
            if let Some((provider, t)) = cpu_provider() {
                self.provider = Some(provider);
                self.source = "WMI";
                return ([Some(t), gpu], None);
            }
        }
        ([None, gpu], None)
    }
}
pub fn probe() {
    let mut sensor = Sensors::default();
    let ([c, g], _) = sensor.sample(Instant::now(), adapter().map(|a| a.id));
    let source = sensor.source;
    println!(
        "Sensores em °C · CPU {} ({source}) · GPU {}",
        number(c),
        number(g)
    );
}
fn number(value: Option<u32>) -> String {
    value.map_or_else(|| "—".into(), |v| v.to_string())
}
#[derive(Default)]
pub struct Heat {
    hot: [bool; 2],
    count: [u8; 2],
    last_cpu: Option<Instant>,
}
impl Heat {
    pub fn read(&mut self, temps: Temps, cpu_at: Option<Instant>) -> Option<String> {
        let mut notices = Vec::new();
        for (i, (threshold, label)) in [(90, "CPU"), (85, "GPU")].into_iter().enumerate() {
            let Some(t) = temps[i] else {
                self.count[i] = 0;
                continue;
            };
            if i == 0 && cpu_at.is_some() {
                if self.last_cpu == cpu_at {
                    continue;
                }
                self.last_cpu = cpu_at;
            }
            if t <= threshold - 5 {
                self.hot[i] = false
            }
            if t >= threshold && !self.hot[i] {
                self.count[i] += 1;
                if self.count[i] >= 3 {
                    self.hot[i] = true;
                    notices.push(format!("{label} {t} °C"))
                }
            } else {
                self.count[i] = 0
            }
        }
        (!notices.is_empty()).then(|| notices.join("   ·   "))
    }
}

// 0.1 ms bins keep memory bounded over long sessions. Total time stays unrounded.
#[derive(Default)]
struct Frames {
    bins: Vec<u32>,
    total: f64,
    count: u64,
}
impl Frames {
    fn add(&mut self, dt: f64) {
        if !(0.0 < dt && dt <= 1000.0) {
            return;
        }
        let bin = ((dt * 10.).round() as usize).max(1);
        if self.bins.len() <= bin {
            self.bins.resize(bin + 1, 0)
        }
        self.bins[bin] += 1;
        self.total += dt;
        self.count += 1;
    }
    fn fps(&self) -> (Option<u32>, Option<u32>) {
        let avg = (self.count > 0).then(|| (1000. * self.count as f64 / self.total).round() as u32);
        if self.count < 100 {
            return (avg, None);
        }
        let worst = self.count.div_ceil(100);
        let mut left = worst;
        let mut ticks = 0;
        for (bin, n) in self.bins.iter().enumerate().rev() {
            let taken = left.min(*n as u64);
            left -= taken;
            ticks += taken * bin as u64;
            if left == 0 {
                break;
            }
        }
        (
            avg,
            Some((10000. * worst as f64 / ticks as f64).round() as u32),
        )
    }
}
// Extra evidence only. The per-user game catalogue may be absent or include non-games.
fn catalog_contains(path: &str) -> bool {
    unsafe {
        let mut root = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("System\\GameConfigStore\\Children"),
            None,
            KEY_READ,
            &mut root,
        )
        .is_err()
        {
            return false;
        }
        let mut key = [0u16; 256];
        let mut buf = [0u16; 1024];
        let mut matched = false;
        for index in 0..4096 {
            let mut len = key.len() as u32;
            if RegEnumKeyExW(
                root,
                index,
                Some(PWSTR(key.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
            .is_err()
            {
                break;
            }
            let mut bytes = std::mem::size_of_val(&buf) as u32;
            if RegGetValueW(
                root,
                PCWSTR(key.as_ptr()),
                w!("MatchedExeFullPath"),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
            .is_ok()
                && bytes >= 2
            {
                let candidate = String::from_utf16_lossy(&buf[..bytes as usize / 2 - 1]);
                if candidate.eq_ignore_ascii_case(path) {
                    matched = true;
                    break;
                }
            }
        }
        let _ = RegCloseKey(root);
        matched
    }
}

fn is_game(image: &Path, registered: impl Fn(&str) -> bool) -> bool {
    let (Some(name), Some(path)) = (image.file_name().and_then(|n| n.to_str()), image.to_str())
    else {
        return false;
    };
    let name = name.to_ascii_lowercase();
    let path = path.to_ascii_lowercase();
    if !image.is_absolute()
        || path.starts_with(r"\\")
        || !name.ends_with(".exe")
        || matches!(
            name.as_str(),
            "chatgpt.exe"
                | "codex.exe"
                | "chrome.exe"
                | "firefox.exe"
                | "brave.exe"
                | "msedge.exe"
                | "msedgewebview2.exe"
                | "opera.exe"
                | "vivaldi.exe"
                | "explorer.exe"
                | "vlc.exe"
                | "mpv.exe"
                | "discord.exe"
                | "applicationframehost.exe"
                | "steamwebhelper.exe"
                | "steam.exe"
                | "spotify.exe"
                | "powerpnt.exe"
                | "mstsc.exe"
                | "ilha.exe"
                | "blender.exe"
                | "obs64.exe"
                | "code.exe"
                | "notepad.exe"
                | "wallpaper32.exe"
                | "wallpaper64.exe"
                | "unity.exe"
                | "unrealeditor.exe"
        )
        || [
            "launcher",
            "crashhandler",
            "crashreport",
            "installer",
            "unins",
            "updater",
        ]
        .iter()
        .any(|part| name.contains(part))
        || path.contains("\\openai.codex_")
        || path.contains("\\wallpaper_engine\\")
    {
        return false;
    }
    if matches!(name.as_str(), "java.exe" | "javaw.exe") {
        return path.contains("\\.minecraft\\")
            || path.contains("\\minecraft launcher\\")
            || (path.contains("\\microsoft.4297127d64ec6_") && path.contains("\\java-runtime-"))
            || (path.contains("\\prismlauncher\\") && registered(&path));
    }
    if name.ends_with("-win64-shipping.exe") || name == "minecraft.windows.exe" {
        return true;
    }
    // A store folder alone also contains launchers, tools and non-game software.
    let store = path.contains("\\steamapps\\common\\")
        || path.contains("\\epic games\\")
        || path.contains("\\xboxgames\\");
    if store && registered(&path) {
        return true;
    }
    let Some(dir) = image.parent() else {
        return false;
    };
    let unity = dir.join("UnityPlayer.dll").is_file()
        && image
            .with_file_name(format!("{}_Data", &name[..name.len() - 4]))
            .is_dir();
    dir.join("MicrosoftGame.config").is_file() || (unity && (store || registered(&path)))
}

// Only use the install folder or executable stem, never the window title or full path.
fn game_name(image: &Path) -> String {
    let stem = image
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let name = match stem.to_ascii_lowercase().as_str() {
        // Only Minecraft runtimes pass the Java filter in is_game.
        "java" | "javaw" => "Minecraft Java",
        "minecraft.windows" => "Minecraft",
        _ => {
            let mut folders = image
                .parent()
                .into_iter()
                .flat_map(Path::iter)
                .filter_map(|s| s.to_str());
            let mut previous = "";
            let folder = folders
                .find(|&part| {
                    let matched = (previous.eq_ignore_ascii_case("steamapps")
                        && part.eq_ignore_ascii_case("common"))
                        || part.eq_ignore_ascii_case("Epic Games")
                        || part.eq_ignore_ascii_case("XboxGames");
                    previous = part;
                    matched
                })
                .and_then(|_| folders.next());
            folder.unwrap_or_else(|| stem.strip_suffix("-Win64-Shipping").unwrap_or(stem))
        }
    };
    let name = name.trim();
    if name.is_empty() {
        return tr("Partida").into();
    }
    let mut short = String::new();
    let mut width = 27;
    for ch in name.chars() {
        width -= if ch.is_ascii() && !matches!(ch, 'W' | 'M') {
            1
        } else {
            2
        };
        if width < 0 {
            short.push('…');
            break;
        }
        short.push(ch);
    }
    short
}

pub struct Game {
    process: HANDLE,
    pid: u32,
    name: String,
    active: Option<Instant>,
    played: Duration,
    top: Temps,
    frames: Frames,
}
impl Drop for Game {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.process);
        }
    }
}
impl Game {
    pub fn current() -> u32 {
        fps::foreground_pid()
    }
    pub fn candidate(pid: u32) -> Option<u32> {
        let image = fps::process_image(pid)?;
        is_game(&image, catalog_contains).then_some(pid)
    }
    pub fn start(pid: u32, now: Instant) -> Option<Self> {
        let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }.ok()?;
        Some(Self {
            process,
            pid,
            name: fps::process_image(pid)
                .as_deref()
                .map(game_name)
                .unwrap_or_else(|| tr("Partida").into()),
            active: Some(now),
            played: Duration::ZERO,
            top: [None; 2],
            frames: Frames::default(),
        })
    }
    pub fn active(&self) -> bool {
        self.active.is_some()
    }
    pub fn exited(&self) -> bool {
        unsafe { WaitForSingleObject(self.process, 0) == WAIT_OBJECT_0 }
    }
    pub fn focus(&mut self, now: Instant) {
        self.set_focus(now, fps::foreground_pid() == self.pid);
    }
    fn set_focus(&mut self, now: Instant, same: bool) {
        if same {
            self.active.get_or_insert(now);
        } else if let Some(start) = self.active.take() {
            self.played += now.duration_since(start)
        }
    }
    pub fn collect(
        &mut self,
        pid: Option<u32>,
        frames: &[f64],
        temps: Temps,
        sampled: [Option<Instant>; 2],
    ) {
        let Some(active) = self.active else { return };
        if pid.is_some_and(|id| id != self.pid) {
            return;
        }
        // The collector can retain a sensor reading from before Alt+Tab.
        for ((peak, t), at) in self.top.iter_mut().zip(temps).zip(sampled) {
            if at.is_some_and(|at| at >= active) {
                *peak = (*peak).max(t)
            }
        }
        if pid == Some(self.pid) {
            for &dt in frames {
                self.frames.add(dt)
            }
        }
    }
    fn seconds(&self, now: Instant) -> u64 {
        (self.played
            + self
                .active
                .map_or(Duration::ZERO, |at| now.saturating_duration_since(at)))
        .as_secs()
    }
    pub fn line(&self, now: Instant) -> String {
        let secs = self.seconds(now);
        let (avg, low) = self.frames.fps();
        format!(
            "{}  ·  {}:{:02}  ·  {} {} FPS  ·  1% low {}",
            self.name,
            secs / 60,
            secs % 60,
            tr("Média"),
            number(avg),
            number(low)
        )
    }
    pub fn summary(&self, now: Instant) -> Option<(String, String)> {
        let secs = self.seconds(now);
        if secs < 5 {
            return None;
        }
        let (avg, low) = self.frames.fps();
        let mut detail = format!("1% low {}", number(low));
        if self.top != [None; 2] {
            detail.push_str(tr(" · Pico"));
            for (label, t) in ["CPU", "GPU"].into_iter().zip(self.top) {
                if let Some(t) = t {
                    detail.push_str(&format!(" {label} {t}°"));
                }
            }
        }
        Some((
            format!(
                "{}:{:02}  ·  {} FPS  ·  {}",
                secs / 60,
                secs % 60,
                number(avg),
                self.name
            ),
            detail,
        ))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn core_temp_v2_validates_layout_units_and_every_core() {
        // SDK byte offsets independent of the parser. Last two flags may be set.
        let mut data = [0u32; 2692 / 4];
        data[1536 / 4] = 4;
        data[1540 / 4] = 1;
        data[2688 / 4] = 2;
        data[2684 / 4] = 0x0101_0000;
        let parse =
            |d: &[u32]| core_temp_cpu(std::mem::size_of_val(d), &|pos| d[pos / 4]).map(|(t, _)| t);
        let start = 1544 / 4;
        data[start..start + 4].copy_from_slice(&[49.5, 54.5, 53.5, 53.5].map(f32::to_bits));
        data[start + 4] = 99f32.to_bits();
        assert_eq!(parse(&data), Some(55));
        assert_eq!(parse(&data[..data.len() - 1]), None);
        for (offset, value) in [
            (1536, 0),
            (1536, 257),
            (1540, 0),
            (1540, 2),
            (2688, 0),
            (2688, 3),
            (2684, 2),
            (2684, 0x100),
            (2684, 0x101),
            (1544, 0),
            (1544, (-2f32).to_bits()),
            (1544, 151f32.to_bits()),
            (1544, f32::NAN.to_bits()),
            (1544, f32::INFINITY.to_bits()),
        ] {
            let mut bad = data;
            bad[offset / 4] = value;
            assert_eq!(parse(&bad), None, "offset={offset}, value={value}");
        }
        data[2684 / 4] = 1;
        data[start..start + 4].copy_from_slice(&[116.6, 128.3, 122., 104.].map(f32::to_bits));
        assert_eq!(parse(&data), Some(54));
    }

    #[test]
    fn core_temp_windows_mapping_expires_disappears_and_recovers() {
        use windows::core::HSTRING;
        use windows::Win32::Foundation::INVALID_HANDLE_VALUE;
        let label = HSTRING::from(format!("Ilha-CoreTemp-test-{}", std::process::id()));
        let name = PCWSTR(label.as_ptr());
        let mut ct = CoreTemp::default();
        let t = Instant::now();
        let at = |s| t + Duration::from_secs(s);
        assert_eq!(ct.read(name, t), None);
        for base in [0, 20] {
            unsafe {
                let file =
                    CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, 8192, name)
                        .unwrap();
                let view = MapViewOfFile(file, FILE_MAP_WRITE, 0, 0, 8192);
                assert!(!view.Value.is_null());
                let p = view.Value.cast::<u32>();
                for (offset, v) in [(1536, 1), (1540, 1), (1544, 92f32.to_bits()), (2688, 2)] {
                    p.add(offset / 4).write_volatile(v)
                }
                let first = ct.read(name, at(base)).unwrap();
                assert_eq!(first, (92, at(base)));
                let mut heat = Heat::default();
                for s in 0..6 {
                    let (level, stamp) = ct.read(name, at(base + s)).unwrap();
                    assert_eq!((level, stamp), first);
                    assert_eq!(heat.read([Some(level), None], Some(stamp)), None);
                }
                assert_eq!(ct.read(name, at(base + 6)), None);
                p.write_volatile(33);
                assert_eq!(ct.read(name, at(base + 7)), Some((92, at(base + 7))));
                p.add(1544 / 4).write_volatile(53f32.to_bits());
                assert_eq!(ct.read(name, at(base + 8)), Some((53, at(base + 8))));
                UnmapViewOfFile(view).unwrap();
                CloseHandle(file).unwrap();
            }
            assert_eq!(ct.read(name, at(base + 9)), None);
        }
    }

    #[test]
    fn wmi_selects_real_cpu_temperatures() {
        for name in ["CPU Package", "CPU Core #4", "Core Max", "E-Core #1"] {
            assert!(cpu_sensor(name));
        }
        for name in [
            "CPU Core #1 Distance to TjMax",
            "GPU Core",
            "System",
            "TZ10",
            "CPU Core #",
        ] {
            assert!(!cpu_sensor(name));
        }
    }

    #[test]
    fn package_is_preferred_and_invalid_samples_never_hide_the_cores() {
        let hottest = cpu_candidate("CPU Core #2", 60.8).max(cpu_candidate("Core Max", 63.0));
        assert_eq!(hottest, Some((false, 63)));
        assert_eq!(
            hottest.max(cpu_candidate("CPU Package", 52.0)),
            Some((true, 52))
        );
        for bad in [0., -1., 151., f64::NAN] {
            assert_eq!(cpu_candidate("CPU Package", bad).max(hottest), hottest);
        }
        assert_eq!(cpu_candidate("GPU Core", 79.), None);
    }

    #[test]
    fn mahm_rejects_invalid_or_stale_values_and_ignores_gpu() {
        let mut words = vec![0u32; 8 + 3 * 331];
        words[..6].copy_from_slice(&[0x4d41484d, 0x20000, 32, 3, 1324, 100]);
        let parse = |data: &[u32], now| mahm_cpu(std::mem::size_of_val(data), now, |i| data[i / 4]);
        let cpu0 = 8 + 325;
        let cpu1 = cpu0 + 331;
        let gpu = cpu1 + 331;
        words[gpu] = 100f32.to_bits();
        assert_eq!(parse(&words, 101), None);
        words[cpu0 + 5] = 0x80;
        words[cpu1 + 5] = 0x80;
        words[cpu0] = f32::NAN.to_bits();
        words[cpu1] = f32::MAX.to_bits();
        assert_eq!(parse(&words, 101), None);
        words[cpu0] = 65.6f32.to_bits();
        words[cpu1] = 54f32.to_bits();
        assert_eq!(parse(&words, 105), Some((66, 100)));
        assert_eq!(parse(&words, 106), None);
        assert_eq!(parse(&words, 90), None);
        assert_eq!(parse(&words[..words.len() - 1], 101), None);
        for (index, bad) in [(0, 0xdead), (1, 0x10000), (2, 0), (3, u32::MAX), (4, 1321)] {
            let mut copy = words.clone();
            copy[index] = bad;
            assert_eq!(parse(&copy, 101), None);
        }
    }

    #[test]
    fn windows_reads_an_isolated_mahm_mapping_and_releases_it() {
        use windows::core::HSTRING;
        use windows::Win32::Foundation::INVALID_HANDLE_VALUE;
        let label = HSTRING::from(format!("Ilha-MAHM-test-{}", std::process::id()));
        let name = PCWSTR(label.as_ptr());
        unsafe {
            let file =
                CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, 4096, name)
                    .unwrap();
            let view = MapViewOfFile(file, FILE_MAP_WRITE, 0, 0, 4096);
            assert!(!view.Value.is_null());
            let p = view.Value.cast::<u32>();
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs() as u32;
            for (i, v) in [0x4d41484d, 0x20000, 32, 1, 1324, stamp]
                .into_iter()
                .enumerate()
            {
                p.add(i).write(v)
            }
            p.add(8 + 325).write(57f32.to_bits());
            p.add(8 + 330).write(0x80);
            assert_eq!(afterburner(name).map(|(t, s, _)| (t, s)), Some((57, stamp)));
            p.write(0xdead);
            assert_eq!(afterburner(name), None);
            UnmapViewOfFile(view).unwrap();
            CloseHandle(file).unwrap();
            assert_eq!(afterburner(name), None);
        }
    }

    #[test]
    fn fullscreen_apps_and_helpers_do_not_start_matches() {
        for p in [
            r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1212\app\ChatGPT.exe",
            r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1212\app\other.exe",
            r"C:\tools\CODEX.EXE",
            r"C:\Browser\msedge.exe",
            r"C:\tools\whatever.exe",
            r"C:\tools\javaw.exe",
            r"C:\Steam\steamapps\common\PEAK\UnityCrashHandler64.exe",
            r"D:\SteamApps\Common\The Last of Us Part I\launcher.exe",
            r"D:\SteamApps\Common\wallpaper_engine\wallpaper64.exe",
            r"D:\SteamApps\Common\Blender\blender.exe",
        ] {
            assert!(!is_game(Path::new(p), |_| true), "{p}");
        }
        assert!(!is_game(
            Path::new(r"C:\steamapps\common\tool\tool.exe"),
            |_| false
        ));
    }

    #[test]
    fn game_identity_uses_the_executable_path() {
        for p in [
            r"C:\Steam\steamapps\common\PEAK\PEAK.exe",
            r"D:\SteamApps\Common\The Last of Us Part I\tlou-i.exe",
        ] {
            assert!(is_game(Path::new(p), |image| image.eq_ignore_ascii_case(p)));
        }
        for p in [
            r"C:\Fixture\AppData\Local\Packages\Microsoft.4297127D64EC6_8wekyb3d8bbwe\LocalCache\Local\runtime\java-runtime-epsilon\bin\javaw.exe",
            r"C:\Games\Example\Binaries\Win64\Game-Win64-Shipping.exe",
        ] {
            assert!(is_game(Path::new(p), |_| false));
        }
    }

    #[test]
    fn local_game_probe() {
        if let Ok(paths) = std::env::var("ILHA_TEST_GAMES") {
            for path in std::env::split_paths(&paths) {
                assert!(
                    is_game(&path, catalog_contains),
                    "Jogo local não identificado"
                );
            }
        }
        if let Ok(pids) = std::env::var("ILHA_TEST_APPS") {
            for pid in pids.split(',') {
                let pid = pid.parse().unwrap();
                assert!(fps::process_image(pid).is_some());
                assert_eq!(Game::candidate(pid), None);
            }
        }
    }
    #[test]
    fn focus_pauses_time_and_filters_frames_without_ending_game() {
        let t = Instant::now();
        let at = |s| t + Duration::from_secs(s);
        let pid = std::process::id();
        let mut game = Game::start(pid, t).unwrap();
        game.name = "PEAK".into();
        assert_eq!(game.summary(at(4)), None);
        assert_eq!(
            game.line(at(5)),
            "PEAK  ·  0:05  ·  Média — FPS  ·  1% low —"
        );
        assert_eq!(game.summary(at(5)).unwrap().1, "1% low —");
        game.collect(Some(pid), &[10.; 100], [Some(65), Some(75)], [Some(t); 2]);
        game.set_focus(at(10), false);
        game.collect(
            Some(pid),
            &[50.; 100],
            [Some(98), Some(99)],
            [Some(at(20)); 2],
        );
        assert!(!game.exited());
        assert!(game.line(at(30)).contains("0:10"));
        game.set_focus(at(40), true);
        game.collect(Some(pid), &[], [Some(98), Some(99)], [Some(at(39)); 2]);
        game.collect(
            Some(pid),
            &[],
            [Some(99), Some(79)],
            [Some(at(39)), Some(at(41))],
        );
        game.collect(
            Some(pid + 1),
            &[50.; 100],
            [Some(98), Some(99)],
            [Some(at(41)); 2],
        );
        game.collect(
            Some(pid),
            &[10.; 100],
            [Some(73), Some(71)],
            [Some(at(42)); 2],
        );
        assert_eq!(
            game.line(at(45)),
            "PEAK  ·  0:15  ·  Média 100 FPS  ·  1% low 100"
        );
        let (title, detail) = game.summary(at(45)).unwrap();
        assert_eq!(title, "0:15  ·  100 FPS  ·  PEAK");
        assert_eq!(detail, "1% low 100 · Pico CPU 73° GPU 79°");
    }
    #[test]
    fn game_label_never_includes_parent_paths_and_preserves_unicode() {
        for (path, expected) in [
            (
                r"D:\SteamApps\Common\The Last of Us Part I\bin\tlou-i.exe",
                "The Last of Us Part I",
            ),
            (
                r"C:\Games\Example\Binaries\Win64\Demo-Win64-Shipping.exe",
                "Demo",
            ),
            (r"D:\.minecraft\bin\javaw.exe", "Minecraft Java"),
            (r"D:\XboxGames\Túnel\Content\main.exe", "Túnel"),
            (r"C:\Games\Arcade.exe", "Arcade"),
        ] {
            assert_eq!(game_name(Path::new(path)), expected);
        }
        let long = game_name(Path::new(
            r"D:\Epic Games\世界世界世界世界世界世界世界世界\bin\main.exe",
        ));
        assert!(long.ends_with('…') && long.chars().count() <= 15);
    }
    #[test]
    fn low_is_slowest_percent_of_frame_times() {
        let mut f = Frames::default();
        for _ in 0..99 {
            f.add(10.)
        }
        assert_eq!(f.fps(), (Some(100), None));
        f.add(50.);
        f.add(5000.);
        assert_eq!(f.fps(), (Some(96), Some(20)));
    }
    #[test]
    fn heat_needs_three_samples_and_cooldown() {
        let mut h = Heat::default();
        for n in [Some(90), None, Some(91), Some(91)] {
            assert!(h.read([n, None], None).is_none())
        }
        assert!(h.read([Some(91), None], None).is_some());
        for n in [88, 94, 94, 94, 85, 95, 95] {
            assert!(h.read([Some(n), None], None).is_none())
        }
        assert!(h.read([Some(95), None], None).is_some());
    }
    #[test]
    fn repeated_mahm_timestamp_does_not_count_again_or_block_gpu() {
        let mut heat = Heat::default();
        let at = Instant::now();
        let hot = [Some(93), Some(86)];
        assert_eq!(heat.read(hot, Some(at)), None);
        assert_eq!(heat.read(hot, Some(at)), None);
        assert_eq!(heat.read(hot, Some(at)).as_deref(), Some("GPU 86 °C"));
        assert_eq!(heat.read(hot, Some(at + Duration::from_secs(1))), None);
        assert_eq!(
            heat.read(hot, Some(at + Duration::from_secs(2))).as_deref(),
            Some("CPU 93 °C")
        );
        let mut switch = Heat::default();
        assert_eq!(switch.read(hot, Some(at)), None);
        assert_eq!(switch.read([Some(92), None], None), None);
        assert_eq!(switch.read(hot, Some(at)), None);
    }
}
