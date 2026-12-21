use crate::i18n::tr;
mod service;

use self::service::Service;
use super::{Reading, Snapshot};
use std::{
    collections::{HashMap, VecDeque},
    io::{BufRead, BufReader, Read, Write},
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        mpsc::{self, Receiver},
        Mutex, OnceLock,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::{
    core::{HSTRING, PCWSTR, PWSTR},
    Win32::{
        Foundation::{CloseHandle, HANDLE, HWND},
        System::{
            Diagnostics::Etw::{
                ControlTraceW, CONTROLTRACE_HANDLE, EVENT_TRACE_CONTROL_STOP,
                EVENT_TRACE_PROPERTIES,
            },
            JobObjects::*,
            Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
            Threading::{
                OpenProcess, QueryFullProcessImageNameW, CREATE_NO_WINDOW, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
        UI::WindowsAndMessaging::{
            GetAncestor, GetClassNameW, GetForegroundWindow, GetShellWindow,
            GetWindowThreadProcessId, IsIconic, GA_ROOT,
        },
    },
};

const BINARY: &str = "PresentMon-2.6.1-x64.exe";
const MAX_LINE_BYTES: usize = 16 * 1024;
const RETRY: Duration = Duration::from_secs(20);
const WINDOW_MS: f64 = 1000.0;
const ETW_DENIED: &str = "ETW negado. Use o serviço oficial do PresentMon";
const ETW_CONFLICT: &str = "Conflito de sessão ETW do PresentMon";

pub(crate) fn fps_trace(message: std::fmt::Arguments<'_>) {
    static LOG: OnceLock<Option<Mutex<std::fs::File>>> = OnceLock::new();
    if let Some(log) = LOG.get_or_init(|| {
        let path = std::env::var_os("ILHA_FPS_LOG")?;
        std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(path)
            .ok()
            .map(Mutex::new)
    }) {
        if let Ok(mut log) = log.lock() {
            let _ = writeln!(log, "qpc_ms={:.3} {message}", now_ms().unwrap_or(0.0));
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub pid: u32,
    pub name: String,
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub(super) fn process_image(pid: u32) -> Option<PathBuf> {
    let process =
        Handle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?);
    let mut buffer = [0_u16; 1024];
    let mut size = buffer.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            process.0,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut size,
        )
    }
    .ok()?;
    Some(PathBuf::from(String::from_utf16_lossy(
        buffer.get(..size as usize)?,
    )))
}

#[derive(Default)]
pub struct Tracker {
    target: Option<Target>,
    candidate: Option<(u32, Instant)>,
    transient_since: Option<Instant>,
    console: Option<Console>,
    service: Option<Service>,
    try_service: Option<Instant>,
    service_active: bool,
    rate: Rate,
    last_frame: Option<f64>,
    start: Option<Instant>,
    retry: Option<(Instant, &'static str)>,
}

impl Tracker {
    pub fn update(&mut self, now: Instant, snapshot: &mut Snapshot) {
        let mut pid = foreground_pid();
        let prior = self.candidate.map_or(0, |(pid, _)| pid);
        if pid == std::process::id() {
            pid = prior;
        }
        if pid == 0 && prior != 0 {
            let since = self.transient_since.get_or_insert(now);
            if now.saturating_duration_since(*since) < Duration::from_millis(600) {
                pid = prior;
            }
        } else {
            self.transient_since = None;
        }
        self.observe(pid, now, snapshot);
    }

    pub fn probe(&mut self, pid: u32, now: Instant, snapshot: &mut Snapshot) {
        self.observe(pid, now, snapshot);
    }

    fn observe(&mut self, pid: u32, now: Instant, snapshot: &mut Snapshot) {
        if self.candidate.is_none_or(|(prior, _)| prior != pid) {
            fps_trace(format_args!(
                "etapa=alvo pid={pid} anterior={:?}",
                self.candidate.map(|(id, _)| id)
            ));
            self.candidate = Some((pid, now));
            self.stop_target();
            self.target = None;
            self.retry = None;
            snapshot.target = None;
            snapshot.fps = Reading::Warming;
            snapshot.trend.clear();
        }
        if pid == 0 {
            snapshot.fps = Reading::Unavailable(tr("Nenhum aplicativo gráfico em primeiro plano"));
            return;
        }
        if self.candidate.is_some_and(|(_, since)| {
            now.saturating_duration_since(since) < Duration::from_millis(350)
        }) {
            return;
        }
        if let Some((until, reason)) = self.retry {
            if now < until {
                snapshot.fps = Reading::Unavailable(reason);
                return;
            }
            self.retry = None;
        }
        if self.start.is_none() {
            // PID from the rendering window is useful even when Windows denies reading the image path.
            let name = process_image(pid)
                .and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned()))
                .unwrap_or_else(|| format!("PID {pid}"));
            if [
                "explorer.exe",
                "dwm.exe",
                "ShellExperienceHost.exe",
                "StartMenuExperienceHost.exe",
                "SearchHost.exe",
            ]
            .iter()
            .any(|excluded| name.eq_ignore_ascii_case(excluded))
            {
                self.fail(
                    now,
                    snapshot,
                    tr("Nenhum aplicativo gráfico em primeiro plano"),
                );
                return;
            }
            fps_trace(format_args!("etapa=processo pid={pid} imagem={name}"));
            let target = Target { pid, name };
            self.target = Some(target.clone());
            snapshot.target = Some(target);
            match self.start_target(pid, now) {
                Ok(()) => {
                    self.start = Some(now);
                    snapshot.fps = Reading::Warming;
                }
                Err(reason) => {
                    self.fail(now, snapshot, reason);
                    return;
                }
            }
        }
        let Some((ms, frequency)) = qpc() else {
            self.fail(now, snapshot, tr("Relógio QPC indisponível"));
            return;
        };
        let rate = &mut self.rate;
        if self.service_active {
            if let Err(reason) = self
                .service
                .as_mut()
                .unwrap()
                .frames(frequency, |event| rate.push(event))
            {
                self.service = None;
                self.fail(now, snapshot, reason);
                return;
            }
        } else if let Some(console) = &mut self.console {
            while let Ok(event) = console.frames.try_recv() {
                rate.push(event);
            }
            if let Some(exit) = console.exit() {
                let reason = console.exit_reason(exit);
                self.fail(now, snapshot, reason);
                return;
            }
        }
        let reading = self.rate.value(ms);
        if self.rate.changed_chain {
            snapshot.trend.clear();
            snapshot.fps = Reading::Warming;
            self.last_frame = None;
        }
        if reading.is_some() {
            if let Some(times) = self
                .rate
                .current_chain
                .and_then(|id| self.rate.chains.get(&id))
            {
                let mut previous = self.last_frame;
                for &ms in times.range(
                    times.partition_point(|ms| self.last_frame.is_some_and(|last| *ms <= last))..,
                ) {
                    if let Some(prior) = previous {
                        snapshot.frame_times.push(ms - prior)
                    }
                    previous = Some(ms);
                }
            }
        }
        if let Some((value, last)) = reading {
            if self.last_frame != Some(last) {
                self.last_frame = Some(last);
                let age = Duration::from_secs_f64((ms - last).max(0.0) / 1000.0);
                let at = now.checked_sub(age).unwrap_or(now);
                snapshot.fps = Reading::Available { value, at };
                snapshot.trend.push_back((at, value));
                fps_trace(format_args!(
                    "etapa=fps pid={pid} cadeia={:x?} valor={value:.3} ultimo_qpc_ms={last:.3} idade_ms={:.1}",
                    self.rate.current_chain,
                    age.as_secs_f64() * 1000.0
                ));
            }
        } else if self.last_frame.is_none()
            && self
                .start
                .is_some_and(|start| now.saturating_duration_since(start) >= Duration::from_secs(2))
        {
            snapshot.fps = Reading::Unavailable(tr("Nenhum quadro exibido recebido do PresentMon"));
        }
        while snapshot
            .trend
            .front()
            .is_some_and(|(at, _)| now.saturating_duration_since(*at) >= Duration::from_secs(10))
        {
            snapshot.trend.pop_front();
        }
        if snapshot.fps.value(now).is_none() {
            snapshot.trend.clear();
        }
    }

    fn start_target(&mut self, pid: u32, now: Instant) -> Result<(), &'static str> {
        if self.service.is_none() && self.try_service.is_none_or(|until| now >= until) {
            match Service::open() {
                Ok(service) => self.service = Some(service),
                Err(reason) => {
                    self.try_service = Some(now + RETRY);
                    fps_trace(format_args!("etapa=servico-indisponivel motivo={reason}"));
                }
            }
        }
        if let Some(service) = &mut self.service {
            match service.track(pid) {
                Ok(()) => {
                    self.service_active = true;
                    return Ok(());
                }
                Err(reason) => fps_trace(format_args!("etapa=servico-sem-pid motivo={reason}")),
            }
        }
        self.console = Some(Console::start(pid)?);
        Ok(())
    }

    fn stop_target(&mut self) {
        self.console = None;
        if let Some(service) = &mut self.service {
            service.untrack();
        }
        self.service_active = false;
        self.rate = Rate::default();
        self.last_frame = None;
        self.start = None;
    }

    fn fail(&mut self, now: Instant, snapshot: &mut Snapshot, reason: &'static str) {
        fps_trace(format_args!("etapa=indisponivel motivo={reason}"));
        self.stop_target();
        snapshot.fps = Reading::Unavailable(reason);
        snapshot.trend.clear();
        self.retry = Some((now + RETRY, reason));
    }
}

pub(super) fn foreground_pid() -> u32 {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd == HWND::default() || hwnd == unsafe { GetShellWindow() } {
        return 0;
    }
    let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
    let hwnd = if root == HWND::default() { hwnd } else { root };
    let mut class = [0u16; 64];
    let count = unsafe { GetClassNameW(hwnd, &mut class) };
    if unsafe { IsIconic(hwnd).as_bool() }
        || [
            "Shell_TrayWnd",
            "Shell_SecondaryTrayWnd",
            "Progman",
            "WorkerW",
            "MultitaskingViewFrame",
        ]
        .iter()
        .any(|name| {
            name.encode_utf16()
                .eq(class[..count.max(0) as usize].iter().copied())
        })
    {
        return 0;
    }
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    pid
}

pub(super) fn binary() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?;
    let path = dir.parent()?.join(BINARY);
    path.is_file().then_some(path)
}

struct Console {
    child: Child,
    name: HSTRING,
    job: Handle,
    readers: Vec<JoinHandle<()>>,
    frames: Receiver<FrameEvent>,
    error: Receiver<&'static str>,
}

impl Console {
    fn start(pid: u32) -> Result<Self, &'static str> {
        let path = binary().ok_or(tr("PresentMon 2.6.1 x64 ausente na pasta da Ilha"))?;
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let name = format!("IlhaPessoal-{}-{nonce}", std::process::id());
        let job = Handle(
            unsafe { CreateJobObjectW(None, PCWSTR::null()) }
                .map_err(|_| tr("Job Object indisponível"))?,
        );
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of_val(&limits) as u32,
            )
        }
        .map_err(|_| tr("Falha ao configurar encerramento do PresentMon"))?;
        fps_trace(format_args!(
            "origem=console pid={pid} auxiliar={BINARY} sessao={name}"
        ));
        let mut child = Command::new(path)
            .args([
                "--process_id",
                &pid.to_string(),
                "--output_stdout",
                "--no_console_stats",
                "--v2_metrics",
                "--qpc_time_ms",
                "--no_track_input",
                "--no_track_gpu",
                "--exclude_dropped",
                "--session_name",
                &name,
                "--terminate_on_proc_exit",
            ])
            .creation_flags(CREATE_NO_WINDOW.0)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| {
                fps_trace(format_args!("etapa=spawn win32={:?}", error.raw_os_error()));
                tr("Windows recusou iniciar o PresentMon")
            })?;
        let name = HSTRING::from(name);
        if unsafe { AssignProcessToJobObject(job.0, HANDLE(child.as_raw_handle())) }.is_err() {
            let _ = child.kill();
            let _ = child.wait();
            stop_trace(&name);
            return Err(tr("Falha ao vincular o PresentMon à Ilha"));
        }
        let (send, frames) = mpsc::sync_channel(4096);
        let (send_error, error) = mpsc::sync_channel(1);
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let reader = thread::spawn(move || {
            read_frames(stdout, pid, |event| {
                if send.try_send(event).is_err() {
                    fps_trace(format_args!("etapa=fila-console pid={pid} descarte=true"));
                }
            })
        });
        let errors = thread::spawn(move || {
            let mut stream = BufReader::new(stderr);
            let mut line = Vec::new();
            while read_line(&mut stream, &mut line) {
                let lower = String::from_utf8_lossy(&line).to_ascii_lowercase();
                let reason = if lower.contains("failed to start trace session")
                    && lower.contains("denied")
                {
                    Some(tr(ETW_DENIED))
                } else if lower.contains("already exists") || lower.contains("already running") {
                    Some(tr(ETW_CONFLICT))
                } else if lower.contains("unrecognized argument")
                    || lower.contains("unknown argument")
                {
                    Some(tr("Argumentos incompatíveis com o PresentMon do pacote"))
                } else if lower.contains("error:") {
                    Some(tr("PresentMon retornou erro durante a coleta"))
                } else {
                    None
                };
                if let Some(reason) = reason {
                    fps_trace(format_args!(
                        "etapa=stderr-console pid={pid} motivo={reason}"
                    ));
                    let _ = send_error.try_send(reason);
                }
            }
        });
        Ok(Self {
            child,
            name,
            job,
            readers: vec![reader, errors],
            frames,
            error,
        })
    }

    fn exit(&mut self) -> Option<Option<i32>> {
        match self.child.try_wait() {
            Ok(None) => None,
            Ok(Some(exit)) => Some(exit.code()),
            Err(_) => Some(None),
        }
    }

    fn exit_reason(&mut self, code: Option<i32>) -> &'static str {
        // On exit the pipe is closed; wait for the stderr reader before interpreting the status.
        for reader in self.readers.drain(..) {
            let _ = reader.join();
        }
        let reason = self
            .error
            .try_iter()
            .last()
            .unwrap_or(tr("PresentMon encerrou ou o aplicativo foi fechado"));
        fps_trace(format_args!(
            "etapa=saida-console codigo={code:?} motivo={reason}"
        ));
        reason
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        // Stop only the trace named for this process and invocation.
        stop_trace(&self.name);
        let _ = self.child.kill();
        let _ = self.child.wait();
        stop_trace(&self.name);
        for worker in self.readers.drain(..) {
            let _ = worker.join();
        }
        let _ = &self.job;
    }
}

fn stop_trace(name: &HSTRING) {
    #[repr(C)]
    struct TraceProperties {
        info: EVENT_TRACE_PROPERTIES,
        buffers: [u16; 2048],
    }
    let mut trace = TraceProperties {
        info: EVENT_TRACE_PROPERTIES::default(),
        buffers: [0; 2048],
    };
    trace.info.Wnode.BufferSize = size_of_val(&trace) as u32;
    trace.info.LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
    trace.info.LogFileNameOffset = trace.info.LoggerNameOffset + 2048;
    unsafe {
        let _ = ControlTraceW(
            CONTROLTRACE_HANDLE::default(),
            name,
            &mut trace.info,
            EVENT_TRACE_CONTROL_STOP,
        );
    };
}

fn qpc() -> Option<(f64, f64)> {
    let (mut count, mut frequency) = (0, 0);
    unsafe {
        QueryPerformanceCounter(&mut count).ok()?;
        QueryPerformanceFrequency(&mut frequency).ok()?;
    }
    (frequency > 0).then_some((count as f64 * 1000.0 / frequency as f64, frequency as f64))
}

#[derive(Clone, Copy)]
struct FrameEvent {
    chain: u64,
    ms: f64,
}

fn display_event(chain: u64, start: f64, latency: f64, displayed: f64) -> Option<FrameEvent> {
    let ms = start + latency;
    // PresentMon preserves address zero for OpenGL/Vulkan events without a DXGI chain.
    (start.is_finite()
        && start > 0.0
        && displayed.is_finite()
        && displayed > 0.0
        && latency >= 0.0
        && ms.is_finite())
    .then_some(FrameEvent { chain, ms })
}

fn now_ms() -> Option<f64> {
    qpc().map(|(ms, _)| ms)
}

struct Columns {
    pid: usize,
    chain: usize,
    start: usize,
    latency: usize,
    displayed: usize,
}

fn csv_fields(line: &str) -> Vec<&str> {
    let mut fields = Vec::new();
    let mut quoted = false;
    let mut start = 0;
    let line = line.trim_start_matches('\u{feff}');
    for (i, ch) in line.char_indices() {
        if ch == '"' {
            quoted = !quoted;
        }
        if ch == ',' && !quoted {
            fields.push(line[start..i].trim().trim_matches('"'));
            start = i + 1;
        }
    }
    fields.push(line[start..].trim().trim_matches('"'));
    fields
}

impl Columns {
    fn parse(fields: &[&str]) -> Option<Self> {
        let index = |name| fields.iter().position(|v| *v == name);
        Some(Self {
            pid: index("ProcessID")?,
            chain: index("SwapChainAddress")?,
            start: index("CPUStartQPCTime")?,
            latency: index("DisplayLatency")?,
            displayed: index("DisplayedTime")?,
        })
    }

    fn event(&self, fields: &[&str], target: u32) -> Option<FrameEvent> {
        if fields.get(self.pid)?.parse::<u32>().ok()? != target {
            return None;
        }
        let chain =
            u64::from_str_radix(fields.get(self.chain)?.trim_start_matches("0x"), 16).ok()?;
        let start = fields.get(self.start)?.parse::<f64>().ok()?;
        let latency = fields.get(self.latency)?.parse::<f64>().ok()?;
        let displayed = fields.get(self.displayed)?.parse::<f64>().ok()?;
        display_event(chain, start, latency, displayed)
    }
}

// Drain oversized records without retaining them or parsing their tails as new rows.
fn read_line(stream: &mut impl BufRead, line: &mut Vec<u8>) -> bool {
    let mut discarding = false;
    loop {
        line.clear();
        let mut chunk = stream.by_ref().take(MAX_LINE_BYTES as u64 + 1);
        match chunk.read_until(b'\n', line) {
            Ok(0) | Err(_) => return false,
            Ok(n) if n > MAX_LINE_BYTES && !line.ends_with(b"\n") => discarding = true,
            Ok(_) if discarding => discarding = false,
            Ok(_) => return true,
        }
    }
}

fn read_frames(mut stream: impl Read, pid: u32, mut emit: impl FnMut(FrameEvent)) {
    let mut columns = None;
    let mut prefix = [0; 2];
    if stream.read_exact(&mut prefix).is_err() {
        return;
    }
    let utf16 = prefix == [0xff, 0xfe];
    let prefix = &prefix[..if utf16 { 0 } else { 2 }];
    let mut stream = BufReader::new(prefix.chain(stream));
    let mut line = Vec::with_capacity(512);
    let mut units = Vec::with_capacity(256);
    loop {
        let text = if utf16 {
            units.clear();
            loop {
                let mut bytes = [0; 2];
                if stream.read_exact(&mut bytes).is_err() {
                    return;
                }
                let unit = u16::from_le_bytes(bytes);
                if unit == 10 {
                    break;
                }
                if units.len() <= MAX_LINE_BYTES / 2 {
                    units.push(unit);
                }
            }
            if units.len() > MAX_LINE_BYTES / 2 {
                continue;
            }
            String::from_utf16_lossy(&units).into()
        } else {
            if !read_line(&mut stream, &mut line) {
                break;
            }
            String::from_utf8_lossy(&line)
        };
        let fields = csv_fields(&text);
        if let Some(columns) = &columns {
            if let Some(event) = Columns::event(columns, &fields, pid) {
                emit(event);
            }
        } else {
            columns = Columns::parse(&fields);
            if columns.is_some() {
                fps_trace(format_args!(
                    "etapa=cabecalho-console pid={pid} utf16={utf16}"
                ));
            }
        }
    }
    if columns.is_none() {
        fps_trace(format_args!("etapa=sem-cabecalho-console pid={pid}"));
    }
}

pub(super) fn replay(csv: &std::path::Path, pid: u32) -> std::io::Result<Option<(usize, f32)>> {
    let mut rate = Rate::default();
    let mut last = 0.0_f64;
    let mut frames = 0;
    read_frames(std::fs::File::open(csv)?, pid, |event| {
        last = last.max(event.ms);
        frames += 1;
        rate.push(event);
    });
    Ok(rate.value(last).map(|(fps, _)| (frames, fps)))
}

#[derive(Default)]
struct Rate {
    chains: HashMap<u64, VecDeque<f64>>,
    current_chain: Option<u64>,
    changed_chain: bool,
}

impl Rate {
    fn push(&mut self, event: FrameEvent) {
        if self.chains.len() >= 32 && !self.chains.contains_key(&event.chain) {
            return;
        }
        let samples = self.chains.entry(event.chain).or_default();
        if samples.back().is_some_and(|last| *last >= event.ms) {
            return;
        }
        if samples.len() == 2048 {
            samples.pop_front();
        }
        samples.push_back(event.ms);
    }

    fn value(&mut self, now: f64) -> Option<(f32, f64)> {
        self.changed_chain = false;
        self.chains.retain(|_, frames| {
            while frames.front().is_some_and(|first| now - first > WINDOW_MS) {
                frames.pop_front();
            }
            !frames.is_empty()
        });
        let (&best, frames) = self.chains.iter().max_by_key(|(id, frames)| {
            (
                frames.len(),
                Some(**id) == self.current_chain,
                std::cmp::Reverse(**id),
            )
        })?;
        let current = self
            .current_chain
            .and_then(|id| self.chains.get(&id).map(|frames| (id, frames)));
        let (id, frames) = current
            .filter(|(_, current)| current.len() >= 2 && current.len() * 5 >= frames.len() * 4)
            .unwrap_or((best, frames));
        if frames.len() < 2 {
            return None;
        }
        self.changed_chain = self.current_chain.is_some_and(|old| old != id);
        self.current_chain = Some(id);
        let last = *frames.back()?;
        let span = last - frames.front()?;
        (span >= 30.0 && last <= now + 100.0)
            .then_some((((frames.len() - 1) as f64 * 1000.0 / span) as f32, last))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_lines_are_skipped_without_losing_the_next_record() {
        let long = "x".repeat(2 * (MAX_LINE_BYTES + 1));
        let csv = format!(
            "Application,ProcessID,SwapChainAddress,CPUStartQPCTime,DisplayLatency,DisplayedTime\n\
             {long}app,7,0x1,1000,10,20\napp,7,0x1,1020,10,20\n{long}"
        );
        let wide: Vec<_> = [0xff, 0xfe]
            .into_iter()
            .chain(csv.encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        for input in [csv.as_bytes(), wide.as_slice()] {
            let mut times = Vec::new();
            read_frames(input, 7, |frame| times.push(frame.ms));
            assert_eq!(times, [1030.0]);
        }
    }

    #[test]
    fn displayed_times_filter_dropped_other_pid_and_other_chains() {
        let csv = "Application,ProcessID,SwapChainAddress,CPUStartQPCTime,DisplayLatency,DisplayedTime\n+                   \"App, gráfico\",7,0x1,1000,10,20\n+                   app,7,0x1,1020,10,20\n+                   app,7,0x1,1030,NA,NA\n+                   app,7,0x1,1040,10,20\n+                   app,7,0x1,1040,10,20\n+                   app,7,0x2,1025,10,20\n+                   app,9,0x1,1060,10,20\n";
        let mut rate = Rate::default();
        read_frames(csv.as_bytes(), 7, |frame| rate.push(frame));
        assert_eq!(rate.value(1055.0), Some((50.0, 1050.0)));
        assert_eq!(rate.value(3000.0), None);
        let wide: Vec<_> = [0xff, 0xfe]
            .into_iter()
            .chain(csv.encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        let mut rate = Rate::default();
        read_frames(wide.as_slice(), 7, |frame| rate.push(frame));
        assert_eq!(rate.value(1055.0), Some((50.0, 1050.0)));
    }

    #[test]
    fn displayed_events_require_real_clock_and_ignore_dropped_frames() {
        assert!(display_event(1, 1000.0, 8.0, f64::NAN).is_none());
        assert!(display_event(1, 1000.0, f64::INFINITY, 16.0).is_none());
        assert!(display_event(1, 0.0, 8.0, 16.0).is_none());
        assert_eq!(display_event(1, 1000.0, 8.0, 16.0).unwrap().ms, 1008.0);
    }

    #[test]
    fn displayed_frames_without_a_dxgi_chain_are_counted_for_the_target() {
        let csv = concat!(
            "Application,ProcessID,SwapChainAddress,CPUStartQPCTime,DisplayLatency,DisplayedTime\n",
            "javaw.exe,7,0x0,1000,5,25\n",
            "javaw.exe,7,0x0,1025,5,25\n",
            "javaw.exe,7,0x0,1030,NA,NA\n",
            "javaw.exe,9,0x0,1040,5,25\n",
            "javaw.exe,7,0x0,1050,5,25\n"
        );
        let mut rate = Rate::default();
        read_frames(csv.as_bytes(), 7, |frame| rate.push(frame));
        assert_eq!(rate.value(1060.0), Some((40.0, 1055.0)));
        assert_eq!(rate.current_chain, Some(0));
    }

    #[test]
    fn preferred_chain_changes_only_when_another_is_dominant() {
        let mut rate = Rate::default();
        for i in 0..10 {
            rate.push(FrameEvent {
                chain: 7,
                ms: 1000.0 + 10.0 * i as f64,
            });
        }
        assert_eq!(rate.value(1100.0).unwrap().0, 100.0);
        for i in 0..20 {
            rate.push(FrameEvent {
                chain: 8,
                ms: 1500.0 + 20.0 * i as f64,
            });
        }
        assert_eq!(rate.value(1900.0).unwrap().0, 50.0);
        assert!(rate.changed_chain);
    }

    #[test]
    fn focus_change_clears_old_target_history_before_new_samples() {
        let mut tracker = Tracker::default();
        let now = Instant::now();
        let mut snapshot = Snapshot {
            fps: Reading::Available {
                value: 120.0,
                at: now,
            },
            target: Some(Target {
                pid: 10,
                name: "Anterior.exe".into(),
            }),
            ..Snapshot::default()
        };
        snapshot.trend.push_back((now, 120.0));
        tracker.observe(11, now, &mut snapshot);
        assert_eq!(snapshot.fps, Reading::Warming);
        assert!(snapshot.trend.is_empty() && snapshot.target.is_none());
        tracker.observe(0, now, &mut snapshot);
        assert!(matches!(snapshot.fps, Reading::Unavailable(_)));
    }
}
