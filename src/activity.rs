use crate::i18n::tr;
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Read, Write},
    time::{Duration, Instant},
};
use windows::{
    core::{w, HSTRING},
    Data::Json::JsonObject,
    Win32::{
        Foundation::{LPARAM, WPARAM},
        UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_APP},
    },
};
static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
pub const SIGNAL: u32 = WM_APP + 52;
pub const ORIGIN: &str = "chrome-extension://glhgabkphcdjdmnijngijfmpijicfdpi/";
pub const START: usize = 1;
pub const ASK: usize = 2;
pub const RESUME: usize = 3;
pub const END: usize = 4;
const BROWSER: usize = 100;
const CLEAR: usize = 201;
const UNKNOWN: usize = 202;
const STEAM: usize = 300;

pub fn post(code: usize, key: u64) {
    unsafe {
        if let Ok(hwnd) = FindWindowW(w!("IlhaPessoal"), w!("Ilha pessoal")) {
            let _ = PostMessageW(Some(hwnd), SIGNAL, WPARAM(code), LPARAM(key as isize));
        }
    }
}
pub(crate) fn hook_message(data: &str) -> Option<(usize, u64)> {
    let input = JsonObject::Parse(&HSTRING::from(data)).ok()?;
    let field = |k: &str| {
        input
            .GetNamedString(&HSTRING::from(k))
            .ok()
            .map(|v| v.to_string_lossy())
    };
    if field("agent_type").is_some_and(|a| !a.is_empty() && a != "main") {
        return None;
    }
    let code = match field("hook_event_name")?.as_str() {
        "UserPromptSubmit" => START,
        "PermissionRequest" => ASK,
        "PreToolUse"
            if field("tool_name")?.ends_with("request_user_input")
                || field("tool_name")?.ends_with("request_user_input_async") =>
        {
            ASK
        }
        "PostToolUse" | "PreModelRequest" => RESUME,
        "Stop" | "Interrupt" => END,
        _ => return None,
    };
    let turn = field("turn_id")
        .filter(|v| !v.is_empty())
        .or_else(|| field("session_id"))?;
    if turn.is_empty() {
        return None;
    }
    let mut hash = DefaultHasher::new();
    turn.hash(&mut hash);
    Some((code, hash.finish().max(1)))
}
pub fn hook() {
    // The host may send prompts or tool input. Never persist the payload or echo any fields.
    let mut data = String::new();
    if io::stdin()
        .take(4 * 1024 * 1024)
        .read_to_string(&mut data)
        .is_ok()
    {
        if let Some((code, key)) = hook_message(&data) {
            post(code, key)
        }
    }
    let _ = writeln!(io::stdout(), "{{}}");
}
pub(crate) fn read_download(stream: &mut impl Read) -> Option<usize> {
    let mut header = [0u8; 4];
    stream.read_exact(&mut header).ok()?;
    let size = u32::from_le_bytes(header) as usize;
    if !(1..=3).contains(&size) {
        return None;
    }
    let mut body = [0u8; 3];
    stream.read_exact(&mut body[..size]).ok()?;
    let value = std::str::from_utf8(&body[..size])
        .ok()?
        .parse::<usize>()
        .ok()?;
    (value <= 102).then_some(BROWSER + value)
}
pub fn browser() {
    let mut input = io::stdin().lock();
    while let Some(code) = read_download(&mut input) {
        post(code, 0);
        let mut out = io::stdout().lock();
        if out
            .write_all(b"\x04\x00\x00\x00true")
            .and_then(|_| out.flush())
            .is_err()
        {
            break;
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Badge {
    Timer(u64, Option<u8>, bool),
    Work(u64),
    Question(u64),
    Transfer(bool, Option<u8>),
    Reaction(Reaction, Instant),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reaction {
    Message,
    Download,
    Ended,
    Complete,
}
impl Reaction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Message => tr("Novo aviso"),
            Self::Download => tr("Baixado"),
            Self::Ended => tr("Encerrada"),
            Self::Complete => tr("Concluída"),
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum CodexState {
    #[default]
    Idle,
    Work(u64),
    Waiting,
    // The connector sends END for both Stop and Interrupt.
    Finished,
    Disabled,
}
#[derive(Default)]
pub struct Activities {
    jobs: HashMap<u64, (Instant, bool)>,
    finished_at: Option<Instant>,
    browser: Option<(Instant, Option<u8>)>,
    steam: Option<Option<u8>>,
}
impl Activities {
    pub fn receive(&mut self, code: usize, key: u64, now: Instant) -> Option<&'static str> {
        let cleared_wait = key != 0
            && matches!(code, START | ASK | END | RESUME)
            && self.jobs.remove(&0).is_some();
        match code {
            // An already running turn can outlive the island. Count from its first observed signal.
            START | ASK | RESUME
                if (code != RESUME || key != 0)
                    && (self.jobs.len() < 32 || self.jobs.contains_key(&key)) =>
            {
                self.finished_at = None;
                let entry = self.jobs.entry(key).or_insert((now, false));
                entry.1 = code == ASK;
            }
            END => {
                let observed = self.jobs.remove(&key).is_some() || cleared_wait;
                if self.jobs.is_empty() && (observed || key == 0) {
                    self.finished_at = Some(now);
                }
            }
            BROWSER..=200 | UNKNOWN => {
                let done = code == 200 && self.browser.is_some();
                self.browser = (code != 200)
                    .then_some((now, (code != UNKNOWN).then_some((code - BROWSER) as u8)));
                if done {
                    return Some(tr("Navegador"));
                }
            }
            CLEAR => self.browser = None,
            STEAM..=399 | 402 => self.steam = Some((code != 402).then_some((code - STEAM) as u8)),
            400 if self.steam.take().is_some() => return Some("Steam"),
            401 => self.steam = None,
            _ => {}
        }
        None
    }
    pub fn clear_codex(&mut self) {
        self.jobs.clear();
        self.finished_at = None;
    }
    pub fn clear_downloads(&mut self) {
        self.steam = None;
        self.browser = None
    }
    pub fn notification(&mut self, waiting: bool, now: Instant) {
        if self.jobs.is_empty() || self.jobs.contains_key(&0) {
            self.receive(if waiting { ASK } else { END }, 0, now);
        }
    }
    fn task_times(&self, now: Instant) -> (Option<u64>, Option<u64>) {
        let mut work = None;
        let mut question = None;
        for (&key, &(at, waiting)) in &self.jobs {
            let elapsed = now.saturating_duration_since(at).as_secs();
            if waiting {
                question =
                    Some(
                        question
                            .unwrap_or(0u64)
                            .max(if key == 0 { u64::MAX } else { elapsed }),
                    );
            }
            work = Some(work.unwrap_or(0u64).max(elapsed));
        }
        (work, question)
    }
    pub fn codex_state(&self, now: Instant) -> CodexState {
        match self.task_times(now) {
            (_, Some(_)) => CodexState::Waiting,
            (Some(elapsed), None) => CodexState::Work(elapsed),
            _ if self
                .finished_at
                .is_some_and(|at| now.saturating_duration_since(at) < Duration::from_secs(5)) =>
            {
                CodexState::Finished
            }
            _ => CodexState::Idle,
        }
    }
    #[cfg(test)]
    fn badge(&mut self, now: Instant) -> Option<Badge> {
        self.visible_badge(now, true, true)
    }
    pub fn visible_badge(&mut self, now: Instant, codex: bool, downloads: bool) -> Option<Badge> {
        if self
            .browser
            .is_some_and(|(at, _)| now.duration_since(at) > Duration::from_secs(9))
        {
            self.browser = None
        }
        let (work, question) = if codex {
            self.task_times(now)
        } else {
            (None, None)
        };
        if let Some(elapsed) = question {
            return Some(Badge::Question(elapsed));
        }
        let transfer = match (self.browser, self.steam) {
            _ if !downloads => None,
            (Some((_, p)), Some(_))
                if now
                    .saturating_duration_since(*EPOCH.get_or_init(|| now))
                    .as_secs()
                    % 14
                    < 7 =>
            {
                Some(Badge::Transfer(false, p))
            }
            (_, Some(p)) => Some(Badge::Transfer(true, p)),
            (Some((_, p)), None) => Some(Badge::Transfer(false, p)),
            _ => None,
        };
        if work.is_some() && transfer.is_some() && work.unwrap_or(0) % 8 >= 5 {
            return transfer;
        }
        if let Some(elapsed) = work {
            return Some(Badge::Work(elapsed));
        }
        transfer
    }
}
pub fn steam_signal(progress: Option<u8>, finished: bool) -> usize {
    if finished {
        400
    } else {
        STEAM + progress.map_or(102, usize::from)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn volume_motion_is_continuous_and_stops_on_target() {
        use crate::notifications::{Alert, Local, Showing};
        let t = Instant::now();
        let show = Showing {
            item: Alert::local(Local::Volume(100, false, 0), "Volume", ""),
            started: t,
        };
        assert_eq!(show.volume_position(t), Some(0.0));
        let mid = show
            .volume_position(t + Duration::from_millis(120))
            .unwrap();
        assert!(mid > 0. && mid < 1.);
        assert_eq!(
            show.volume_position(t + Duration::from_millis(300)),
            Some(1.)
        );
    }
    #[test]
    fn browser_protocol_bounded() {
        assert_eq!(read_download(&mut &b"\x02\0\0\x0052"[..]), Some(152));
        assert_eq!(read_download(&mut &b"\x03\0\0\x00999"[..]), None);
        assert_eq!(read_download(&mut &b"\xff\xff\xff\xff"[..]), None);
    }
    #[test]
    fn status_and_elapsed_follow_the_right_task() {
        let t = Instant::now();
        let mut a = Activities::default();
        a.receive(START, 7, t);
        a.receive(ASK, 7, t);
        a.receive(END, 5, t);
        assert_eq!(
            a.badge(t + Duration::from_secs(65)),
            Some(Badge::Question(65))
        );
        a.receive(RESUME, 7, t);
        assert_eq!(a.badge(t + Duration::from_secs(70)), Some(Badge::Work(70)));
        a.receive(END, 7, t);
        assert_eq!(a.badge(t), None);
        a.notification(true, t);
        assert!(matches!(a.badge(t), Some(Badge::Question(_))));
        a.notification(false, t);
        assert_eq!(a.badge(t), None);
    }
    #[test]
    fn codex_tab_tracks_parallel_tasks_even_when_the_badge_shows_a_download() {
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let mut a = Activities::default();
        a.receive(END, 99, start);
        assert_eq!(a.codex_state(start), CodexState::Idle);
        a.receive(START, 1, start);
        a.receive(RESUME, 2, at(2));
        a.receive(152, 0, at(4));
        assert_eq!(
            a.visible_badge(at(4), false, true),
            Some(Badge::Transfer(false, Some(52)))
        );
        assert_eq!(a.visible_badge(at(5), true, false), Some(Badge::Work(5)));
        assert_eq!(a.visible_badge(at(5), false, false), None);
        assert_eq!(a.badge(at(5)), Some(Badge::Transfer(false, Some(52))));
        assert_eq!(a.codex_state(at(5)), CodexState::Work(5));
        a.receive(ASK, 2, at(6));
        assert_eq!(a.codex_state(at(6)), CodexState::Waiting);
        a.notification(false, at(7));
        a.receive(END, 1, at(7));
        assert_eq!(a.codex_state(at(7)), CodexState::Waiting);
        a.receive(RESUME, 2, at(8));
        assert_eq!(a.codex_state(at(8)), CodexState::Work(6));
        a.receive(END, 2, at(9));
        assert_eq!(a.codex_state(at(9)), CodexState::Finished);
        assert_eq!(a.badge(at(9)), Some(Badge::Transfer(false, Some(52))));
        a.receive(END, 2, at(12));
        assert_eq!(a.codex_state(at(13)), CodexState::Finished);
        assert_eq!(a.codex_state(at(14)), CodexState::Idle);
    }
    #[test]
    fn standalone_notification_and_manual_clear_update_the_codex_tab() {
        let t = Instant::now();
        let mut a = Activities::default();
        a.notification(false, t);
        assert_eq!(a.codex_state(t), CodexState::Finished);
        assert_eq!(a.badge(t), None);
        a.clear_codex();
        assert_eq!(a.codex_state(t), CodexState::Idle);
        a.notification(true, t);
        assert_eq!(a.codex_state(t), CodexState::Waiting);
        a.receive(END, 42, t);
        assert_eq!(a.codex_state(t), CodexState::Finished);
        a.receive(START, 17, t);
        assert_eq!(a.codex_state(t), CodexState::Work(0));
        a.clear_codex();
        assert_eq!(a.codex_state(t), CodexState::Idle);
    }
    #[test]
    fn resume_after_restart_observes_work_without_resetting_elapsed() {
        let t = Instant::now();
        let mut a = Activities::default();
        a.receive(RESUME, 0, t);
        assert_eq!(a.badge(t), None);
        a.receive(RESUME, 7, t);
        a.receive(RESUME, 7, t + Duration::from_secs(3));
        assert_eq!(a.badge(t + Duration::from_secs(5)), Some(Badge::Work(5)));
        a.receive(END, 7, t + Duration::from_secs(6));
        assert_eq!(a.badge(t + Duration::from_secs(6)), None);
    }
    #[test]
    fn browser_expiry_and_interruption_never_suggest_completion() {
        let mut a = Activities::default();
        let t = Instant::now();
        a.receive(152, 0, t);
        assert_eq!(a.badge(t), Some(Badge::Transfer(false, Some(52))));
        assert_eq!(a.badge(t + Duration::from_secs(10)), None);
        assert_eq!(a.receive(200, 0, t), None);
        a.receive(150, 0, t);
        assert_eq!(a.receive(CLEAR, 0, t), None);
        a.receive(190, 0, t);
        assert_eq!(a.receive(200, 0, t), Some("Navegador"));
    }
}
