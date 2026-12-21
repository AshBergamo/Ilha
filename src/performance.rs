use crate::i18n::tr;
mod fps;

pub fn bundled_fps() -> bool {
    fps::binary().is_some()
}
pub mod game;

pub(crate) use fps::fps_trace;

use std::{
    collections::{HashMap, VecDeque},
    sync::{mpsc, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{FILETIME, HWND, LPARAM, WPARAM},
        Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE},
        System::{
            Performance::*,
            SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Threading::{GetActiveProcessorGroupCount, GetSystemTimes},
        },
        UI::WindowsAndMessaging::{PostMessageW, WM_APP},
    },
};

pub const PERFORMANCE_CHANGED: u32 = WM_APP + 30;
const INTERVAL: Duration = Duration::from_millis(500);
const GRACE: Duration = Duration::from_millis(650);
const STALE: Duration = Duration::from_secs(2);
const THERMAL_TTL: Duration = Duration::from_secs(6);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reading<T> {
    Warming,
    Available { value: T, at: Instant },
    Stale { at: Instant },
    Unavailable(&'static str),
}

impl<T: Copy> Reading<T> {
    pub fn value(self, now: Instant) -> Option<T> {
        match self {
            Self::Available { value, at } if now.saturating_duration_since(at) < STALE => {
                Some(value)
            }
            _ => None,
        }
    }

    pub fn detail(self, now: Instant) -> &'static str {
        match self {
            Self::Warming => tr("Aguardando amostras"),
            Self::Stale { .. } => tr("Leitura desatualizada"),
            Self::Available { .. } if self.value(now).is_none() => tr("Leitura desatualizada"),
            Self::Available { .. } => "",
            Self::Unavailable(reason) => reason,
        }
    }

    fn update(&mut self, value: Option<T>, now: Instant, reason: &'static str) {
        *self = match (value, *self) {
            (Some(value), _) => Self::Available { value, at: now },
            (None, Self::Available { value, at }) if now.duration_since(at) < STALE => {
                Self::Available { value, at }
            }
            (None, Self::Available { at, .. } | Self::Stale { at }) => Self::Stale { at },
            (None, _) => Self::Unavailable(reason),
        };
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Memory {
    pub used: u64,
    pub total: Option<u64>,
}

impl Memory {
    pub fn fraction(self) -> Option<f32> {
        let total = self.total?;
        (total > 0 && self.used <= total).then(|| self.used as f32 / total as f32)
    }
}

fn rounded_mb(bytes: u64) -> u64 {
    bytes / 1_000_000 + u64::from(bytes % 1_000_000 >= 500_000)
}

pub fn mb(bytes: u64) -> String {
    let raw = rounded_mb(bytes).to_string();
    let mut formatted = String::with_capacity(raw.len() + raw.len() / 3);
    for (i, digit) in raw.chars().enumerate() {
        if i != 0 && (raw.len() - i) % 3 == 0 {
            formatted.push(if crate::i18n::english() { ',' } else { '.' });
        }
        formatted.push(digit);
    }
    formatted
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Luid(pub u32, pub u32);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adapter {
    pub id: Luid,
    pub name: String,
    dedicated: u64,
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub cpu: Reading<f32>,
    pub ram: Reading<Memory>,
    pub gpu: Reading<f32>,
    pub vram: Reading<Memory>,
    pub fps: Reading<f32>,
    pub adapter: Option<Adapter>,
    pub target: Option<fps::Target>,
    pub frame_times: Vec<f64>,
    pub temperatures: game::Temps,
    pub sampled: Option<Instant>,
    pub cpu_source_at: Option<Instant>,
    pub cpu_source: &'static str,
    pub trend: VecDeque<(Instant, f32)>,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            cpu: Reading::Warming,
            ram: Reading::Warming,
            gpu: Reading::Warming,
            vram: Reading::Warming,
            fps: Reading::Warming,
            adapter: None,
            target: None,
            frame_times: Vec::new(),
            temperatures: [None; 2],
            sampled: None,
            cpu_source_at: None,
            cpu_source: "",
            trend: VecDeque::new(),
        }
    }
}

impl Snapshot {
    pub fn tooltip(&self, metric: usize, now: Instant) -> String {
        let memory = |memory: Memory| {
            let used = mb(memory.used);
            memory.total.map_or_else(
                || tr_format!("{used} MB · capacidade indisponível", used = used),
                |total| {
                    let capacity = mb(total);
                    memory.fraction().map_or_else(
                        || tr_format!("{used} de {capacity} MB", used = used, capacity = capacity),
                        |n| {
                            let percentage = format!("{:.1}", n * 100.0)
                                .replace('.', if crate::i18n::english() { "." } else { "," });
                            tr_format!(
                                "{used} de {capacity} MB · {percentage}%",
                                used = used,
                                capacity = capacity,
                                percentage = percentage
                            )
                        },
                    )
                },
            )
        };
        let adapter = self
            .adapter
            .as_ref()
            .map_or(tr("Adaptador indisponível"), |a| a.name.as_str());
        match metric {
            0 => {
                if self.cpu.value(now).is_some() {
                    if self.sampled.is_some() && self.temperatures_at(now)[0].is_none() {
                        tr("Uso da CPU · temperatura indisponível nesta sessão").into()
                    } else if self.cpu_source == game::CORE_TEMP {
                        tr(game::CORE_TEMP).into()
                    } else {
                        tr("CPU do sistema · tempo ocupado entre amostras").into()
                    }
                } else {
                    self.cpu.detail(now).into()
                }
            }
            1 => self
                .ram
                .value(now)
                .map_or_else(|| self.ram.detail(now).into(), memory),
            2 => {
                let name = self
                    .target
                    .as_ref()
                    .map_or("", |target| target.name.as_str());
                if self.fps.value(now).is_some() {
                    tr_format!("FPS exibido · PresentMon · {name}", name = name)
                } else if name.is_empty() {
                    self.fps.detail(now).into()
                } else {
                    format!("{} · {name}", self.fps.detail(now))
                }
            }
            3 => {
                if self.gpu.value(now).is_some() {
                    tr_format!("{adapter} · motor mais ocupado", adapter = adapter)
                } else {
                    format!("{} · {adapter}", self.gpu.detail(now))
                }
            }
            4 => {
                if let Some(value) = self.vram.value(now) {
                    format!("{} · {adapter}", memory(value))
                } else {
                    format!("{} · {adapter}", self.vram.detail(now))
                }
            }
            _ => String::new(),
        }
    }
}

pub const HISTORY_SECS: u64 = 60;
pub const SERIES: [&str; 6] = ["CPU", "GPU", "RAM", "FPS", "CPU °C", "GPU °C"];
pub type Values = [Option<f32>; 6];

impl Snapshot {
    pub fn temperatures_at(&self, now: Instant) -> game::Temps {
        let Some(at) = self.sampled else {
            return [None; 2];
        };
        if now.saturating_duration_since(at) >= THERMAL_TTL {
            return [None; 2];
        }
        let [cpu, gpu] = self.temperatures;
        [
            cpu.filter(|_| {
                self.cpu_source_at
                    .is_none_or(|t| now.saturating_duration_since(t) < THERMAL_TTL)
            }),
            gpu,
        ]
    }

    pub fn values(&self, now: Instant) -> Values {
        let [cpu_temp, gpu_temp] = self.temperatures_at(now);
        [
            self.cpu.value(now),
            self.gpu.value(now),
            self.ram
                .value(now)
                .and_then(Memory::fraction)
                .map(|v| v * 100.),
            self.fps.value(now),
            cpu_temp.map(|v| v as f32),
            gpu_temp.map(|v| v as f32),
        ]
    }
}

#[derive(Default)]
pub struct Display {
    pub snapshot: Snapshot,
    pub game_line: Option<String>,
    pub charts: bool,
    pub history: VecDeque<(Instant, Values)>,
    history_pid: Option<u32>,
    pub pinned: bool,
    pin: (f32, Option<Instant>),
    levels: [Option<f32>; 4],
    changed: Option<Instant>,
    animate_level: [bool; 4],
}

impl Display {
    pub fn record(&mut self, s: &Snapshot, now: Instant) {
        while self.history.front().is_some_and(|(at, _)| {
            now.saturating_duration_since(*at) > Duration::from_secs(HISTORY_SECS)
        }) {
            self.history.pop_front();
        }
        let pid = s.target.as_ref().map(|t| t.pid);
        // Pausing FPS leaves a gap. Only a confirmed change of target invalidates the series.
        if pid.is_some() && self.history_pid != pid {
            for (_, v) in &mut self.history {
                v[3] = None;
            }
            self.history_pid = pid;
        }
        if self
            .history
            .back()
            .is_none_or(|(at, _)| now.saturating_duration_since(*at) >= Duration::from_secs(1))
        {
            self.history.push_back((now, s.values(now)));
        }
    }
    pub fn needs_repaint(
        &self,
        previous: &Snapshot,
        before: Instant,
        now: Instant,
        compact: Option<crate::app::extras::Capsule>,
    ) -> bool {
        let a = &self.snapshot;
        let temps = a.temperatures_at(now);
        let last_temps = previous.temperatures_at(before);
        let rounded = |reading: Reading<f32>, at| reading.value(at).map(f32::round_ties_even);
        let memory = |reading: Reading<Memory>, at| reading.value(at).map(|m| rounded_mb(m.used));
        if let Some(prefs) = compact {
            let [cpu, ram, fps, gpu, vram] = prefs.visible;
            let temp_changed = |i: usize| prefs.temps && temps[i] != last_temps[i];
            cpu && (temp_changed(0) || rounded(a.cpu, now) != rounded(previous.cpu, before))
                || gpu && (temp_changed(1) || rounded(a.gpu, now) != rounded(previous.gpu, before))
                || fps && rounded(a.fps, now) != rounded(previous.fps, before)
                || ram && memory(a.ram, now) != memory(previous.ram, before)
                || vram && memory(a.vram, now) != memory(previous.vram, before)
        } else {
            temps != last_temps
                || a.cpu_source != previous.cpu_source
                || a.cpu.value(now) != previous.cpu.value(before)
                || a.gpu.value(now) != previous.gpu.value(before)
                || a.fps.value(now) != previous.fps.value(before)
                || a.ram.value(now) != previous.ram.value(before)
                || a.vram.value(now) != previous.vram.value(before)
                || a.fps.detail(now) != previous.fps.detail(before)
                || a.adapter != previous.adapter
                || a.target != previous.target
                || a.trend != previous.trend
        }
    }

    fn targets(&self, now: Instant) -> [Option<f32>; 4] {
        [
            self.snapshot.cpu.value(now).map(|n| n / 100.0),
            self.snapshot.gpu.value(now).map(|n| n / 100.0),
            self.snapshot.ram.value(now).and_then(Memory::fraction),
            self.snapshot.vram.value(now).and_then(Memory::fraction),
        ]
    }

    pub fn levels(&self, now: Instant) -> [Option<f32>; 4] {
        let t = self.changed.map_or(1.0, |at| {
            (now.saturating_duration_since(at).as_secs_f32() / 0.18).clamp(0.0, 1.0)
        });
        let t = t * (2.0 - t);
        let target = self.targets(now);
        std::array::from_fn(|i| {
            target[i].map(|n| {
                self.levels[i]
                    .filter(|_| self.animate_level[i])
                    .map_or(n, |old| old + (n - old) * t)
            })
        })
    }

    pub fn update(&mut self, snapshot: Snapshot, now: Instant, animate: bool) -> Snapshot {
        self.record(&snapshot, now);
        let before = self.targets(now);
        let current = self.levels(now);
        let previous = std::mem::replace(&mut self.snapshot, snapshot);
        let target = self.targets(now);
        if target != before {
            self.animate_level = std::array::from_fn(|i| {
                current[i]
                    .zip(target[i])
                    .is_some_and(|(old, new)| (old - new).abs() >= 0.008)
            });
            self.changed = (animate && self.animate_level.contains(&true)).then_some(now);
            self.levels = current;
        }
        previous
    }

    pub fn pin_progress(&self, now: Instant) -> f32 {
        let goal = f32::from(self.pinned);
        let t = self.pin.1.map_or(1.0, |at| {
            (now.saturating_duration_since(at).as_secs_f32() / 0.15).clamp(0.0, 1.0)
        });
        self.pin.0 + (goal - self.pin.0) * t * t * (3.0 - 2.0 * t)
    }

    pub fn toggle_pin(&mut self, now: Instant, animate: bool) {
        self.pin = (self.pin_progress(now), animate.then_some(now));
        self.pinned = !self.pinned;
    }

    pub fn moving(&self, now: Instant) -> bool {
        self.changed
            .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_millis(180))
            || self
                .pin
                .1
                .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_millis(150))
    }

    pub fn settle(&mut self) {
        self.pin.1 = None;
        self.changed = None;
    }
}

#[derive(Clone, Copy)]
struct CpuTimes {
    idle: u64,
    kernel: u64,
    user: u64,
}

impl CpuTimes {
    fn read() -> Option<Self> {
        let (mut idle, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()? };
        let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
        Some(Self {
            idle: ticks(idle),
            kernel: ticks(kernel),
            user: ticks(user),
        })
    }

    fn usage(self, before: Self) -> Option<f32> {
        let total = self
            .kernel
            .checked_sub(before.kernel)?
            .checked_add(self.user.checked_sub(before.user)?)?;
        let idle = self.idle.checked_sub(before.idle)?;
        (total > 0).then(|| Some(100.0 * total.checked_sub(idle)? as f32 / total as f32))?
    }
}

fn ram() -> Option<Memory> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe { GlobalMemoryStatusEx(&mut status).ok()? };
    Some(Memory {
        used: status.ullTotalPhys.checked_sub(status.ullAvailPhys)?,
        total: (status.ullTotalPhys != 0).then_some(status.ullTotalPhys),
    })
}

fn adapter() -> Option<Adapter> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        (0..32)
            .map_while(|i| factory.EnumAdapters1(i).ok())
            .filter_map(|a| a.GetDesc1().ok())
            .filter(|d| d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0)
            .map(|d| Adapter {
                id: Luid(d.AdapterLuid.HighPart as u32, d.AdapterLuid.LowPart),
                name: String::from_utf16_lossy(
                    d.Description.split(|c| *c == 0).next().unwrap_or(&[]),
                ),
                dedicated: d.DedicatedVideoMemory as u64,
            })
            .max_by_key(|a| (a.dedicated, std::cmp::Reverse((a.id.0, a.id.1))))
    }
}

fn adapter_instance(name: &str) -> Option<(Luid, u32, &str)> {
    let (_, key) = name.split_once("luid_")?;
    let mut fields = key.splitn(5, '_');
    let hex = |v: &str| u32::from_str_radix(v.strip_prefix("0x")?, 16).ok();
    let id = Luid(hex(fields.next()?)?, hex(fields.next()?)?);
    if fields.next()? != "phys" {
        return None;
    }
    Some((
        id,
        fields.next()?.parse().ok()?,
        fields.next().unwrap_or(""),
    ))
}

fn busiest_engine(rows: impl IntoIterator<Item = (String, f64)>, id: Luid) -> Option<f32> {
    // Some providers can expose both a total and per-process rows for a motor.
    type EngineUsage = (HashMap<u32, f64>, Option<f64>);
    let mut engines: HashMap<(u32, u32), EngineUsage> = HashMap::new();
    for (name, usage) in rows {
        let Some((luid, physical, rest)) = adapter_instance(&name) else {
            continue;
        };
        if luid != id || !usage.is_finite() || !(0.0..=101.0).contains(&usage) {
            continue;
        }
        let Some(motor) = rest
            .strip_prefix("eng_")
            .and_then(|s| s.split('_').next())
            .and_then(|s| s.parse().ok())
        else {
            continue;
        };
        let (processes, total) = engines.entry((physical, motor)).or_default();
        if let Some(pid) = name
            .strip_prefix("pid_")
            .and_then(|s| s.split('_').next())
            .and_then(|s| s.parse::<u32>().ok())
        {
            processes
                .entry(pid)
                .and_modify(|old| *old = old.max(usage))
                .or_insert(usage);
        } else if name.starts_with("luid_") {
            *total = Some(total.map_or(usage, |old| old.max(usage)));
        }
    }
    let mut greatest = None::<f64>;
    for (processes, total) in engines.into_values() {
        let value = total.unwrap_or_else(|| processes.values().sum());
        // A small tolerance covers sampling jitter. Larger inconsistent totals are invalid.
        if value > 101.0 {
            return None;
        }
        greatest = Some(greatest.map_or(value, |old| old.max(value)));
    }
    greatest.map(|value| value.min(100.0) as f32)
}

const GPU_PATH: PCWSTR = w!(r"\GPU Engine(*)\Utilization Percentage");
const VRAM_PATH: PCWSTR = w!(r"\GPU Adapter Memory(*)\Dedicated Usage");
const PDH_NO_SCALE: u32 = 0x1000;
const PDH_NO_CAP: u32 = 0x8000;

struct GpuCounters {
    query: PDH_HQUERY,
    engine: Option<PDH_HCOUNTER>,
    memory: Option<PDH_HCOUNTER>,
    buffer: Vec<usize>,
    warmed: bool,
}

impl GpuCounters {
    fn open() -> Option<Self> {
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }
            let add = |path| {
                let mut counter = PDH_HCOUNTER::default();
                (PdhAddEnglishCounterW(query, path, 0, &mut counter) == 0).then_some(counter)
            };
            Some(Self {
                query,
                engine: add(GPU_PATH),
                memory: add(VRAM_PATH),
                buffer: Vec::new(),
                warmed: false,
            })
        }
    }

    fn array(
        &mut self,
        counter: PDH_HCOUNTER,
        format: PDH_FMT,
    ) -> Option<&[PDH_FMT_COUNTERVALUE_ITEM_W]> {
        let mut bytes = (self.buffer.len() * size_of::<usize>()) as u32;
        let mut count = 0;
        for _ in 0..3 {
            let data = (!self.buffer.is_empty()).then(|| self.buffer.as_mut_ptr().cast());
            let rc = unsafe {
                PdhGetFormattedCounterArrayW(counter, format, &mut bytes, &mut count, data)
            };
            if rc == 0 {
                if count == 0 {
                    return Some(&[]);
                }
                if count as usize
                    > self.buffer.len() * size_of::<usize>()
                        / size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>()
                {
                    return None;
                }
                // The aligned buffer owns the array and the strings until the next PDH call on it.
                return Some(unsafe {
                    std::slice::from_raw_parts(self.buffer.as_ptr().cast(), count as usize)
                });
            }
            if rc != PDH_MORE_DATA || bytes > 16 * 1024 * 1024 {
                return None;
            }
            self.buffer
                .resize((bytes as usize).div_ceil(size_of::<usize>()), 0);
            bytes = (self.buffer.len() * size_of::<usize>()) as u32;
        }
        None
    }

    fn read(&mut self, adapter: &Adapter) -> (Option<f32>, Option<Memory>) {
        if unsafe { PdhCollectQueryData(self.query) } != 0 {
            return (None, None);
        }
        let valid = |row: &&PDH_FMT_COUNTERVALUE_ITEM_W| {
            matches!(
                row.FmtValue.CStatus,
                PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA
            ) && !row.szName.is_null()
        };
        let gpu = if self.warmed {
            self.engine.and_then(|engine| {
                let rows = self.array(
                    engine,
                    PDH_FMT(PDH_FMT_DOUBLE.0 | PDH_NO_CAP | PDH_NO_SCALE),
                )?;
                busiest_engine(
                    rows.iter().filter(valid).filter_map(|row| unsafe {
                        Some((
                            row.szName.to_string().ok()?,
                            row.FmtValue.Anonymous.doubleValue,
                        ))
                    }),
                    adapter.id,
                )
            })
        } else {
            self.warmed = true;
            None
        };
        let vram = self
            .memory
            .filter(|_| adapter.dedicated > 0)
            .and_then(|counter| {
                let rows = self.array(counter, PDH_FMT(PDH_FMT_LARGE.0 | PDH_NO_SCALE))?;
                let mut physical = HashMap::<u32, u64>::new();
                for row in rows.iter().filter(valid) {
                    let Ok(name) = (unsafe { row.szName.to_string() }) else {
                        continue;
                    };
                    let Some((id, node, "")) = adapter_instance(&name) else {
                        continue;
                    };
                    if id == adapter.id {
                        let used =
                            u64::try_from(unsafe { row.FmtValue.Anonymous.largeValue }).ok()?;
                        physical
                            .entry(node)
                            .and_modify(|old| *old = (*old).max(used))
                            .or_insert(used);
                    }
                }
                if physical.is_empty() {
                    return None;
                }
                let used = physical.into_values().try_fold(0_u64, u64::checked_add)?;
                Some(Memory {
                    used,
                    total: (adapter.dedicated >= used).then_some(adapter.dedicated),
                })
            });
        (gpu, vram)
    }
}

impl Drop for GpuCounters {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

pub(super) struct Sampler {
    snapshot: Snapshot,
    cpu: Option<CpuTimes>,
    one_group: bool,
    counters: Option<GpuCounters>,
    refresh_gpu: Instant,
}

impl Sampler {
    fn new(now: Instant) -> Self {
        Self {
            snapshot: Snapshot::default(),
            cpu: None,
            one_group: unsafe { GetActiveProcessorGroupCount() } == 1,
            counters: None,
            refresh_gpu: now,
        }
    }

    fn restart_resources(&mut self, now: Instant) {
        let mut fresh = Self::new(now);
        // The FPS tracker still owns its session and has already published the last frame.
        fresh.snapshot.fps = self.snapshot.fps;
        fresh.snapshot.target = self.snapshot.target.take();
        fresh.snapshot.trend = std::mem::take(&mut self.snapshot.trend);
        *self = fresh;
    }

    fn replace_adapter(&mut self, next: Option<Adapter>) {
        if next.as_ref().map(|d| d.id) != self.snapshot.adapter.as_ref().map(|d| d.id) {
            self.counters = None;
            self.snapshot.gpu = Reading::Warming;
            self.snapshot.vram = Reading::Warming;
            self.snapshot.temperatures[1] = None;
        }
        self.snapshot.adapter = next;
    }

    fn missing_gpu_metrics(&self, now: Instant) -> bool {
        self.snapshot.adapter.as_ref().is_some_and(|a| {
            self.snapshot.gpu.value(now).is_none()
                || (a.dedicated > 0 && self.snapshot.vram.value(now).is_none())
        })
    }

    fn sample(&mut self, now: Instant) {
        if self.one_group {
            let before = self.cpu;
            self.cpu = CpuTimes::read();
            if let (None, Some(_)) = (before, self.cpu) {
                self.snapshot.cpu = Reading::Warming;
            } else {
                self.snapshot.cpu.update(
                    self.cpu.zip(before).and_then(|(a, b)| a.usage(b)),
                    now,
                    tr("GetSystemTimes indisponível ou intervalo inválido"),
                );
            }
        } else {
            self.snapshot.cpu = Reading::Unavailable(tr("CPU com vários grupos de processadores"));
        }
        self.snapshot
            .ram
            .update(ram(), now, tr("Memória física indisponível"));
        if now >= self.refresh_gpu {
            self.refresh_gpu = now + Duration::from_secs(8);
            self.replace_adapter(adapter());
            if self.missing_gpu_metrics(now) {
                if let Some(counters) =
                    GpuCounters::open().filter(|p| p.engine.is_some() || p.memory.is_some())
                {
                    self.counters = Some(counters);
                }
            }
        }
        let (gpu, vram, warming) = self
            .counters
            .as_mut()
            .zip(self.snapshot.adapter.as_ref())
            .map_or((None, None, false), |(counters, adapter)| {
                let warming = !counters.warmed && counters.engine.is_some();
                let (gpu, vram) = counters.read(adapter);
                (gpu, vram, warming && counters.warmed)
            });
        if !warming {
            self.snapshot
                .gpu
                .update(gpu, now, tr("Motor da GPU indisponível no PDH"));
        }
        self.snapshot
            .vram
            .update(vram, now, tr("VRAM dedicada indisponível no PDH/DXGI"));
    }
}

#[derive(Default, Copy, Clone, Debug, PartialEq, Eq)]
pub enum Demand {
    #[default]
    Off,
    Sensors,
    GameSensors,
    Game,
    Resources,
    ResourcesGame,
    Full,
    FullGame,
}
impl Demand {
    fn sensors_only(self) -> bool {
        matches!(self, Self::Sensors | Self::GameSensors)
    }
    fn full(self) -> bool {
        self.resources_only() || self.tracks_fps()
    }
    fn resources_only(self) -> bool {
        matches!(self, Self::Resources | Self::ResourcesGame)
    }
    fn tracks_fps(self) -> bool {
        matches!(self, Self::Full | Self::FullGame | Self::Game)
    }
    fn thermal_interval(self) -> Duration {
        Duration::from_secs(match self {
            Self::Game | Self::GameSensors | Self::FullGame | Self::ResourcesGame => 1,
            Self::Full | Self::Resources => 2,
            Self::Sensors | Self::Off => 5,
        })
    }
}
type SamplingRequest = (Demand, bool);

#[derive(Default)]
pub struct Monitor {
    worker: Option<(mpsc::Sender<SamplingRequest>, JoinHandle<()>)>,
    latest: std::sync::Arc<Mutex<Option<Snapshot>>>,
    active: Demand,
    eco: bool,
    probe_pid: Option<u32>,
}

impl Monitor {
    pub fn set_probe_pid(&mut self, pid: u32) {
        self.probe_pid = Some(pid);
    }

    pub fn demand(&mut self, hwnd: HWND, active: Demand, eco: bool) {
        if self.active == active && (active == Demand::Off || self.eco == eco) {
            return;
        }
        if self.worker.is_none() && active != Demand::Off {
            let (send, recv) = mpsc::channel();
            let latest = self.latest.clone();
            let window = hwnd.0 as usize;
            let probe_pid = self.probe_pid;
            let Ok(thread) = thread::Builder::new()
                .name("ilha-metricas".into())
                .spawn(move || run(window, recv, &latest, probe_pid))
            else {
                return;
            };
            self.worker = Some((send, thread));
        }
        if let Some((tx, _)) = &self.worker {
            let _ = tx.send((active, eco));
            self.eco = eco;
        }
        self.active = active;
        fps_trace(format_args!("etapa=demanda ativo={active:?}"));
    }

    pub fn take(&self) -> Option<Snapshot> {
        self.latest.lock().ok()?.take()
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        if let Some((tx, worker)) = self.worker.take() {
            drop(tx);
            let _ = worker.join();
        }
    }
}

fn run(
    hwnd: usize,
    rx: mpsc::Receiver<SamplingRequest>,
    latest: &Mutex<Option<Snapshot>>,
    probe_pid: Option<u32>,
) {
    let _com = unsafe {
        windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_MULTITHREADED,
        )
    };
    let mut sensors = game::Sensors::default();
    let mut sampler = None::<Sampler>;
    let mut fps = fps::Tracker::default();
    let mut stop = None;
    let mut next_resources = Instant::now();
    let mut running = Demand::Off;
    let mut eco = false;
    let mut last_poll = Instant::now();
    let mut last_notification = None::<Instant>;
    loop {
        let message = if running != Demand::Off {
            let interval = running.thermal_interval();
            let due = sampler
                .as_ref()
                .and_then(|s| s.snapshot.sampled)
                .map_or(interval, |last| interval.saturating_sub(last.elapsed()));
            let delay = if running.resources_only() && stop.is_none() {
                due.min(next_resources.saturating_duration_since(Instant::now()))
            } else if running.sensors_only() && stop.is_none() {
                due
            } else {
                due.min(Duration::from_millis(250))
            };
            match rx.recv_timeout(delay) {
                Ok(demand) => Some(demand),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match rx.recv() {
                Ok(demand) => Some(demand),
                Err(_) => break,
            }
        };
        let now = Instant::now();
        let restart_resources =
            !running.sensors_only() && now.saturating_duration_since(last_poll) >= STALE;
        last_poll = now;
        match message.map(|(mode, save)| {
            eco = save;
            mode
        }) {
            Some(Demand::Off) => stop = Some((now + GRACE, Demand::Off)),
            Some(mode) if mode.sensors_only() && running.full() => stop = Some((now + GRACE, mode)),
            Some(mode) => {
                if running.tracks_fps() && mode.resources_only() {
                    fps = fps::Tracker::default();
                    if let Some(s) = &mut sampler {
                        s.snapshot.fps = Reading::Warming;
                        s.snapshot.target = None;
                    }
                }
                if running.sensors_only() && mode.full() {
                    next_resources = now;
                    if let Some(s) = &mut sampler {
                        s.refresh_gpu = now;
                    }
                }
                running = mode;
                stop = None;
            }
            _ => {}
        }
        if let Some((_, mode)) = stop.filter(|(end, _)| now >= *end) {
            // Do not count the same heat spike twice when unpinning the overlay.
            let last = sampler.take().map(|s| s.snapshot);
            if mode.sensors_only() {
                if let Some(previous) = last {
                    let mut fresh = Sampler::new(now);
                    fresh.snapshot.sampled = previous.sampled;
                    fresh.snapshot.temperatures = previous.temperatures;
                    fresh.snapshot.cpu_source_at = previous.cpu_source_at;
                    fresh.snapshot.cpu_source = previous.cpu_source;
                    fresh.snapshot.adapter = previous.adapter;
                    sampler = Some(fresh);
                }
            }
            fps = fps::Tracker::default();
            running = mode;
            stop = None;
            if let Ok(mut slot) = latest.lock() {
                *slot = None;
            }
        }
        if running == Demand::Off {
            continue;
        }
        let first = sampler.is_none();
        let sampler = sampler.get_or_insert_with(|| Sampler::new(now));
        if restart_resources && !first {
            sampler.restart_resources(now);
        }
        if running.full() && (first || restart_resources || now >= next_resources) {
            sampler.sample(now);
            next_resources = now
                + if running == Demand::Game || eco {
                    Duration::from_secs(1)
                } else {
                    INTERVAL
                };
        }
        if sampler
            .snapshot
            .sampled
            .is_none_or(|last| now.duration_since(last) >= running.thermal_interval())
        {
            if running.sensors_only() && now >= sampler.refresh_gpu {
                sampler.replace_adapter(adapter());
                sampler.refresh_gpu = now + Duration::from_secs(60);
            }
            let gpu_id = sampler.snapshot.adapter.as_ref().map(|a| a.id);
            (
                sampler.snapshot.temperatures,
                sampler.snapshot.cpu_source_at,
            ) = sensors.sample(now, gpu_id);
            sampler.snapshot.cpu_source = sensors.source;
            sampler.snapshot.sampled = Some(now);
        }
        sampler.snapshot.frame_times.clear();
        if !running.tracks_fps() {
            sampler.snapshot.trend.clear()
        } else if let Some(pid) = probe_pid {
            fps.probe(pid, now, &mut sampler.snapshot);
        } else {
            fps.update(now, &mut sampler.snapshot);
        }
        if let Ok(mut slot) = latest.lock() {
            // A modal loop may consume the message without taking the snapshot.
            // Retry on an existing sampling tick, never with a busy repost loop.
            let notify = slot.is_none()
                || last_notification.is_none_or(|at| at.elapsed() >= Duration::from_secs(1));
            if let Some(before) = slot
                .as_mut()
                .filter(|s| s.target == sampler.snapshot.target && s.frame_times.len() < 8192)
            {
                before.frame_times.append(&mut sampler.snapshot.frame_times);
                std::mem::swap(&mut before.frame_times, &mut sampler.snapshot.frame_times);
            }
            *slot = Some(sampler.snapshot.clone());
            if notify {
                let posted = unsafe {
                    PostMessageW(
                        Some(HWND(hwnd as *mut _)),
                        PERFORMANCE_CHANGED,
                        WPARAM(0),
                        LPARAM(0),
                    )
                };
                if posted.is_err() {
                    *slot = None;
                } else {
                    last_notification = Some(Instant::now());
                }
            }
        }
    }
    drop(sensors);
    if _com.is_ok() {
        unsafe { windows::Win32::System::Com::CoUninitialize() }
    }
}

pub fn probe(pid: Option<u32>) {
    let mut sampler = Sampler::new(Instant::now());
    let mut fps = fps::Tracker::default();
    for _ in 0..12 {
        let now = Instant::now();
        sampler.sample(now);
        if let Some(pid) = pid {
            fps.probe(pid, now, &mut sampler.snapshot);
        }
        println!("{:?}", sampler.snapshot);
        thread::sleep(INTERVAL);
    }
}

pub fn fps_probe(pid: Option<u32>, seconds: u64) {
    let since = Instant::now();
    let length = Duration::from_secs(seconds);
    let mut tracker = fps::Tracker::default();
    let mut snapshot = Snapshot::default();
    let mut last = None;
    while since.elapsed() < length {
        let now = Instant::now();
        if let Some(pid) = pid {
            tracker.probe(pid, now, &mut snapshot);
        } else {
            tracker.update(now, &mut snapshot);
        }
        let result = (snapshot.target.clone(), snapshot.fps);
        if last.as_ref() != Some(&result) {
            println!(
                "{:.3}s alvo={:?} fps={:?}",
                since.elapsed().as_secs_f64(),
                result.0,
                result.1
            );
            last = Some(result);
        }
        thread::sleep(Duration::from_millis(250));
    }
}

pub fn replay(path: &std::path::Path, pid: u32) -> windows::core::Result<()> {
    match fps::replay(path, pid).map_err(|error| {
        windows::core::Error::new(windows::Win32::Foundation::E_FAIL, error.to_string())
    })? {
        Some((frames, fps)) => {
            println!("PresentMon offline: {frames} quadros válidos do PID de teste, {fps:.2} FPS exibidos.");
            Ok(())
        }
        None => Err(windows::core::Error::new(
            windows::Win32::Foundation::E_FAIL,
            "Sem quadros suficientes do PID informado.",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pausing_fps_keeps_history_until_another_target_is_confirmed() {
        let mut display = Display::default();
        let start = Instant::now();
        let mut snapshot = Snapshot::default();
        for (second, pid) in [Some(5), None, Some(5), Some(8)].into_iter().enumerate() {
            let at = start + Duration::from_secs(second as u64);
            snapshot.target = pid.map(|pid| fps::Target {
                pid,
                name: "teste".into(),
            });
            snapshot.fps = if pid.is_some() {
                Reading::Available { value: 90., at }
            } else {
                Reading::Warming
            };
            display.record(&snapshot, at);
            if second == 2 {
                assert_eq!(display.history[0].1[3], Some(90.));
                assert_eq!(display.history[1].1[3], None);
                assert_eq!(display.history[2].1[3], Some(90.));
            }
        }
        assert!(display.history.iter().take(3).all(|(_, v)| v[3].is_none()));
        assert_eq!(display.history[3].1[3], Some(90.));
    }

    #[test]
    fn history_is_bounded_and_never_stitches_unrelated_games() {
        let mut d = Display::default();
        let start = Instant::now();
        let mut snap = Snapshot {
            target: Some(fps::Target {
                pid: 5,
                name: "teste".into(),
            }),
            ..Default::default()
        };
        for i in 0..=360 {
            let now = start + Duration::from_millis(i * 250);
            snap.fps = Reading::Available {
                value: 120.,
                at: now,
            };
            snap.ram = Reading::Available {
                value: Memory {
                    used: 4,
                    total: Some(8),
                },
                at: now,
            };
            d.record(&snap, now);
        }
        assert_eq!(d.history.len(), 61);
        assert_eq!(
            d.history.front().unwrap().0,
            start + Duration::from_secs(30)
        );
        assert_eq!(
            d.history.back().unwrap().1,
            [None, None, Some(50.), Some(120.), None, None]
        );
        snap.target.as_mut().unwrap().pid = 8;
        snap.fps = Reading::Warming;
        d.record(&snap, start + Duration::from_secs(91));
        assert!(d
            .history
            .iter()
            .all(|(_, v)| v[3].is_none() && v[2] == Some(50.)));
        d.record(&snap, start + Duration::from_secs(152));
        assert_eq!(d.history.len(), 1);
        assert_eq!(d.history.back().unwrap().1, [None; 6]);
    }
    #[test]
    fn rereading_cpu_does_not_extend_its_lifetime_or_expire_gpu() {
        let at = Instant::now();
        let sample = Snapshot {
            temperatures: [Some(90), Some(55)],
            sampled: Some(at + Duration::from_secs(5)),
            cpu_source_at: Some(at),
            ..Default::default()
        };
        assert_eq!(
            sample.temperatures_at(at + Duration::from_secs(5)),
            sample.temperatures
        );
        assert_eq!(sample.temperatures_at(at + THERMAL_TTL), [None, Some(55)]);
        assert_eq!(sample.values(at + THERMAL_TTL)[4], None);
    }

    #[test]
    fn integrated_gpu_keeps_its_counters_and_switch_discards_only_gpu() {
        let now = Instant::now();
        let mut s = Sampler::new(now);
        let device = |id, dedicated| {
            Some(Adapter {
                id: Luid(0, id),
                name: String::new(),
                dedicated,
            })
        };
        s.replace_adapter(device(1, 0));
        s.snapshot.gpu = Reading::Available {
            value: 12.,
            at: now,
        };
        s.snapshot.temperatures = [Some(75), Some(60)];
        s.replace_adapter(device(1, 0));
        assert!(!s.missing_gpu_metrics(now));
        assert_eq!(s.snapshot.temperatures[1], Some(60));
        s.replace_adapter(device(2, 1024));
        assert_eq!(s.snapshot.temperatures, [Some(75), None]);
        assert_eq!(s.snapshot.gpu, Reading::Warming);
        s.snapshot.gpu = Reading::Available {
            value: 12.,
            at: now,
        };
        assert!(s.missing_gpu_metrics(now));
        s.replace_adapter(None);
        assert!(!s.missing_gpu_metrics(now));
    }

    #[test]
    fn core_temp_identifies_the_hottest_core_only_while_fresh() {
        let now = Instant::now();
        let mut d = Display::default();
        d.snapshot.sampled = Some(now);
        d.snapshot.temperatures = [Some(55), Some(44)];
        d.snapshot.cpu = Reading::Available {
            value: 20.,
            at: now,
        };
        let before = d.snapshot.clone();
        d.snapshot.cpu_source = game::CORE_TEMP;
        d.snapshot.cpu_source_at = Some(now);
        assert!(d.needs_repaint(&before, now, now, None));
        assert_eq!(d.snapshot.tooltip(0, now), game::CORE_TEMP);
        let later = now + THERMAL_TTL;
        d.snapshot.sampled = Some(later);
        d.snapshot.cpu = Reading::Available {
            value: 24.,
            at: later,
        };
        assert!(d.snapshot.tooltip(0, later).contains("indisponível"));
        assert_eq!(d.snapshot.temperatures_at(later), [None, Some(44)]);
    }

    #[test]
    fn temperatures_expire_without_affecting_usage_and_recover() {
        let start = Instant::now();
        let now = start + Duration::from_secs(6);
        let mut display = Display::default();
        display.snapshot.sampled = Some(start);
        display.snapshot.temperatures = [Some(48), Some(40)];
        display.snapshot.cpu = Reading::Available {
            value: 32.,
            at: now,
        };
        let s = &display.snapshot;
        assert_eq!(s.temperatures_at(start), [Some(48), Some(40)]);
        assert_eq!(s.temperatures_at(now), [None; 2]);
        assert_eq!(s.values(now)[0], Some(32.));
        assert!(s.tooltip(0, now).contains("indisponível"));
        assert!(display.needs_repaint(s, start, now, Some(Default::default())));
        display.snapshot.sampled = Some(now);
        display.snapshot.temperatures = [None, Some(38)];
        assert_eq!(display.snapshot.temperatures_at(now), [None, Some(38)]);
        display.snapshot.temperatures[0] = Some(50);
        assert_eq!(display.snapshot.temperatures_at(now)[0], Some(50));
    }

    #[test]
    fn compact_repaint_matches_display_rounding() {
        let mut display = Display::default();
        let now = Instant::now();
        let compact = Some(Default::default());
        display.snapshot.cpu = Reading::Available {
            value: 2.5,
            at: now,
        };
        let last = display.snapshot.clone();
        display.snapshot.cpu = Reading::Available {
            value: 2.6,
            at: now,
        };
        assert!(display.needs_repaint(&last, now, now, compact));
        assert_eq!(rounded_mb(499_999), 0);
        assert_eq!(rounded_mb(500_000), 1);
    }

    #[test]
    fn pinned_temperatures_repaint_only_when_readings_change() {
        let mut display = Display::default();
        let now = Instant::now();
        for pair in [
            [Some(50), None],
            [Some(50), Some(37)],
            [Some(51), Some(37)],
            [None, Some(37)],
            [None, None],
        ] {
            let last = display.snapshot.clone();
            display.snapshot.temperatures = pair;
            display.snapshot.sampled = Some(now);
            for compact in [Some(Default::default()), None] {
                assert!(display.needs_repaint(&last, now, now, compact));
            }
            let hidden = crate::app::extras::Capsule {
                temps: false,
                ..Default::default()
            };
            assert!(!display.needs_repaint(&last, now, now, Some(hidden)));
            let same = display.snapshot.clone();
            assert!(!display.needs_repaint(&same, now, now, Some(Default::default())));
        }
    }

    #[test]
    fn metrics_recover_after_a_lost_window_message() {
        use windows::Win32::UI::WindowsAndMessaging::{PeekMessageW, MSG, PM_REMOVE};
        // A null HWND posts to the worker thread, so use a hidden window on the test desktop.
        crate::diagnostics::isolated(|| unsafe {
            let hwnd = crate::app::create_window()?;
            let mut monitor = Monitor::default();
            monitor.set_probe_pid(0);
            monitor.demand(hwnd, Demand::Full, false);
            let wait = |limit: Duration| {
                let start = Instant::now();
                let mut msg = MSG::default();
                while start.elapsed() < limit {
                    if PeekMessageW(
                        &mut msg,
                        Some(hwnd),
                        PERFORMANCE_CHANGED,
                        PERFORMANCE_CHANGED,
                        PM_REMOVE,
                    )
                    .as_bool()
                    {
                        return true;
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                false
            };
            // Simulate a modal loop consuming the notification without taking the snapshot.
            assert!(wait(Duration::from_secs(12)), "first publication missing");
            let start = Instant::now();
            assert!(wait(Duration::from_secs(5)), "collector stopped notifying");
            let recovered = monitor.take().unwrap();
            assert!(matches!(recovered.ram, Reading::Available { at, .. } if at >= start));
            assert!(recovered.cpu.value(Instant::now()).is_some());
            println!(
                "CPU/RAM retomadas em {:?} após perder o aviso",
                start.elapsed()
            );
            assert!(wait(Duration::from_secs(3)));
            assert!(monitor.take().is_some());
            drop(monitor);
            windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd)?;
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn thermal_intervals_include_pinned_and_sensors_only_games() {
        for mode in [
            Demand::Game,
            Demand::GameSensors,
            Demand::FullGame,
            Demand::ResourcesGame,
        ] {
            assert_eq!(mode.thermal_interval(), Duration::from_secs(1));
        }
        assert!(Demand::GameSensors.sensors_only());
        assert!(Demand::Game.full());
        assert!(Demand::FullGame.full());
        for mode in [Demand::Resources, Demand::ResourcesGame] {
            assert!(mode.full() && !mode.tracks_fps());
        }
        assert!(Demand::FullGame.tracks_fps() && Demand::Game.tracks_fps());
        assert_eq!(Demand::Resources.thermal_interval(), Duration::from_secs(2));
        assert_eq!(Demand::Sensors.thermal_interval(), Duration::from_secs(5));
        assert_eq!(Demand::Full.thermal_interval(), Duration::from_secs(2));
    }

    #[test]
    #[ignore = "timed Windows worker probe with simulated game demand"]
    fn measure_thermal_worker() {
        let mut monitor = Monitor::default();
        monitor.set_probe_pid(0);
        for mode in [
            Demand::Sensors,
            Demand::Game,
            Demand::FullGame,
            Demand::ResourcesGame,
            Demand::Full,
            Demand::Resources,
            Demand::GameSensors,
        ] {
            monitor.demand(HWND::default(), mode, false);
            let start = Instant::now();
            let mut stamps = Vec::new();
            let count = if mode == Demand::Sensors { 2 } else { 3 };
            while stamps.len() < count && start.elapsed() < Duration::from_secs(12) {
                if let Some(t) = monitor.take().and_then(|s| s.sampled) {
                    if t >= start && stamps.last() != Some(&t) {
                        stamps.push(t);
                    }
                }
                thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(stamps.len(), count, "{mode:?}");
            for times in stamps.windows(2) {
                let elapsed = times[1].duration_since(times[0]);
                println!("{mode:?} intervalo {elapsed:?}");
                assert!(
                    elapsed >= mode.thermal_interval()
                        && elapsed < mode.thermal_interval() + Duration::from_millis(350)
                );
            }
        }
    }

    #[test]
    fn cpu_uses_kernel_including_idle() {
        let before = CpuTimes {
            idle: 5,
            kernel: 20,
            user: 3,
        };
        let after = CpuTimes {
            idle: 30,
            kernel: 90,
            user: 33,
        };
        assert_eq!(after.usage(before), Some(75.0));
        assert_eq!(before.usage(after), None);
        assert_eq!(before.usage(before), None);
        assert_eq!(CpuTimes { idle: 200, ..after }.usage(before), None);
    }

    #[test]
    fn memory_uses_decimal_bytes_and_keeps_unknown_capacity() {
        assert_eq!(mb(10_381_700_000), "10.382");
        assert_eq!(mb(0), "0");
        assert_eq!(
            Memory {
                used: 1024,
                total: None
            }
            .fraction(),
            None
        );
        assert_eq!(
            Memory {
                used: 6_144_000_000,
                total: Some(8_000_000_000)
            }
            .fraction(),
            Some(0.768)
        );
    }

    #[test]
    fn gpu_combines_processes_on_the_same_motor_and_ignores_other_gpus() {
        let row = |pid, low, engine, n| {
            (
                format!("pid_{pid}_luid_0x0_0x{low}_phys_0_eng_{engine}_engtype_3d"),
                n,
            )
        };
        assert_eq!(
            busiest_engine(
                [
                    row(1, 1, 0, 40.0),
                    row(2, 1, 0, 25.0),
                    row(2, 1, 0, 25.0),
                    row(3, 1, 1, 50.0),
                    row(4, 2, 0, 90.0)
                ],
                Luid(0, 1)
            ),
            Some(65.0)
        );
        assert_eq!(busiest_engine([row(1, 1, 0, 0.0)], Luid(0, 1)), Some(0.0));
        assert_eq!(busiest_engine([row(1, 2, 0, 90.0)], Luid(0, 1)), None);
        assert_eq!(
            busiest_engine([row(1, 1, 0, 60.0), row(2, 1, 0, 60.0)], Luid(0, 1)),
            None
        );
        assert_eq!(
            busiest_engine(
                [
                    row(1, 1, 0, 40.0),
                    ("luid_0x0_0x1_phys_0_eng_0_engtype_3d".into(), 55.0)
                ],
                Luid(0, 1)
            ),
            Some(55.0)
        );
    }

    #[test]
    fn readings_distinguish_zero_and_expiration() {
        let now = Instant::now();
        let mut value = Reading::Warming;
        assert_eq!(value.value(now), None);
        value.update(Some(0.0), now, "teste");
        assert_eq!(value.value(now), Some(0.0));
        value.update(None, now + STALE, "teste");
        assert_eq!(value, Reading::Stale { at: now });
    }

    #[test]
    fn restart_of_resource_counters_preserves_fps_session_publication() {
        let now = Instant::now();
        let mut sampler = Sampler::new(now);
        sampler.snapshot.fps = Reading::Available {
            value: 42.0,
            at: now,
        };
        sampler.snapshot.target = Some(fps::Target {
            pid: 123,
            name: "javaw.exe".into(),
        });
        sampler.snapshot.trend.push_back((now, 42.0));
        sampler.snapshot.cpu = Reading::Available {
            value: 20.0,
            at: now,
        };

        sampler.restart_resources(now + STALE);

        assert_eq!(sampler.snapshot.cpu, Reading::Warming);
        assert_eq!(
            sampler.snapshot.fps,
            Reading::Available {
                value: 42.0,
                at: now
            }
        );
        assert_eq!(sampler.snapshot.fps.value(now + STALE), None);
        assert_eq!(sampler.snapshot.target.unwrap().pid, 123);
        assert_eq!(sampler.snapshot.trend.pop_front(), Some((now, 42.0)));
    }
}
