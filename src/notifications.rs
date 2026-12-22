use crate::i18n::tr;
use crate::{media, model::Cover};
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    sync::{mpsc, Arc, RwLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows::{
    core::{Interface, Result, HSTRING},
    ApplicationModel::AppInfo,
    Foundation::{Size, TypedEventHandler},
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        UI::WindowsAndMessaging::PostMessageW,
    },
    UI::Notifications::{
        KnownNotificationBindings,
        Management::{
            UserNotificationListener as Listener, UserNotificationListenerAccessStatus as Access,
        },
        NotificationKinds, UserNotification, UserNotificationChangedEventArgs,
    },
};

const SOURCES: [&str; 2] = [
    "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App",
    "OpenAI.Codex_2p2nqsd0c76g0!App",
];
type Handler = TypedEventHandler<Listener, UserNotificationChangedEventArgs>;

fn logo(info: &AppInfo) -> Result<Cover> {
    let source = info.DisplayInfo()?.GetLogo(Size {
        Width: 96.0,
        Height: 96.0,
    })?;
    let icon = media::decode_image(source.cast()?)?;
    // Store tiles include transparent padding. Keep every visible pixel of the original glyph.
    let (w, h) = (icon.width as usize, icon.height as usize);
    let mut margin = w.min(h) / 3;
    for (i, px) in icon.pixels.chunks_exact(4).enumerate() {
        if px[3] > 0 {
            let (x, y) = (i % w, i / w);
            margin = margin.min(x).min(y).min(w - 1 - x).min(h - 1 - y);
        }
    }
    let margin = margin.saturating_sub(2);
    if margin == 0 {
        return Ok(icon);
    }
    let mut pixels = Vec::with_capacity((w - 2 * margin) * (h - 2 * margin) * 4);
    for y in margin..h - margin {
        pixels.extend_from_slice(&icon.pixels[(y * w + margin) * 4..((y + 1) * w - margin) * 4]);
    }
    Ok(Cover {
        width: (w - 2 * margin) as u32,
        height: (h - 2 * margin) as u32,
        pixels,
    })
}

pub fn probe() -> Result<()> {
    for (name, id) in ["WhatsApp", "Codex"].into_iter().zip(SOURCES) {
        match AppInfo::GetFromAppUserModelId(&HSTRING::from(id)).and_then(|info| logo(&info)) {
            Ok(icon) => println!("{name}: ícone {}×{}.", icon.width, icon.height),
            Err(error) => println!("{name}: ícone indisponível ({:?}).", error.code()),
        }
    }
    let started = Instant::now();
    match installed_apps() {
        Ok(apps) => println!(
            "Seletor: {} identificadores no Windows em {:.1} ms.",
            apps.len(),
            started.elapsed().as_secs_f64() * 1000.0
        ),
        Err(error) => println!("Catálogo indisponível ({:?}).", error.code()),
    }
    let listener = Listener::Current()?;
    let status = listener.GetAccessStatus()?;
    println!(
        "Windows: acesso {}. Sem pedido de acesso nem leitura de texto.",
        match status {
            Access::Allowed => "permitido",
            Access::Denied => "negado",
            _ => "não definido",
        }
    );
    if status == Access::Allowed {
        let list = media::wait(listener.GetNotificationsAsync(NotificationKinds::Toast)?)?;
        let _ = list.Size()?;
        println!("Consulta da coleção disponível. Conteúdo não consultado.");
        match listener.NotificationChanged(&Handler::new(|_, _| Ok(()))) {
            Ok(t) => {
                listener.RemoveNotificationChanged(t)?;
                println!("Inscrição e remoção do evento passaram.");
            }
            Err(e) => println!("Inscrição indisponível ({:?}).", e.code()),
        }
    }
    Ok(())
}

pub const CHANGED: u32 = 0x8011;
pub const PERMISSION: u32 = 0x8012;
// Delay after a completed scan, only if Windows cannot deliver events.
// No catch-up loop or concurrent requests when the collection is slow.
const POLL: Duration = Duration::from_millis(750);
const QUIET_POLL: Duration = Duration::from_millis(1250);
const BURST: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub enabled: bool,
    pub whatsapp: bool,
    pub codex: bool,
    pub preview: bool,
    pub new_apps: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            enabled: false,
            whatsapp: true,
            codex: true,
            preview: false,
            new_apps: true,
        }
    }
}

impl Options {
    pub fn active(self) -> bool {
        self.enabled
    }
}

// Rules store stable Windows app identities, never toast titles or message text.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Rules(pub BTreeMap<String, bool>);
impl Rules {
    pub fn allows(&self, opts: Options, id: &str) -> bool {
        if id.eq_ignore_ascii_case(SOURCES[0]) {
            opts.whatsapp
        } else if id.eq_ignore_ascii_case(SOURCES[1]) {
            opts.codex
        } else {
            self.0
                .get(&id.to_ascii_lowercase())
                .copied()
                .unwrap_or(opts.new_apps)
        }
    }
    pub fn set(&mut self, opts: &mut Options, id: &str, on: bool) {
        if id.eq_ignore_ascii_case(SOURCES[0]) {
            opts.whatsapp = on;
        } else if id.eq_ignore_ascii_case(SOURCES[1]) {
            opts.codex = on;
        } else if valid_id(id) {
            self.0.insert(id.to_ascii_lowercase(), on);
        }
    }
}
fn valid_id(id: &str) -> bool {
    !id.trim().is_empty() && id.len() <= 1024 && !id.chars().any(char::is_control)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Whatsapp,
    Codex,
    App { id: String, name: String },
}

impl Source {
    fn from_id(id: &str) -> Option<Self> {
        [Self::Whatsapp, Self::Codex]
            .into_iter()
            .find(|s| id.eq_ignore_ascii_case(s.id()))
    }
    pub fn identify(id: &str, name: &str) -> Option<Self> {
        if !valid_id(id) {
            return None;
        }
        if let Some(s) = Self::from_id(id) {
            return Some(s);
        }
        let mut label = clean(name);
        if label.is_empty() || label.contains(['/', '\\']) {
            label = clean(id.rsplit(['!', '\\', '/']).next().unwrap_or(""));
            if label.is_empty() {
                label = tr("Aplicativo").into();
            }
        }
        Some(Self::App {
            id: id.to_ascii_lowercase(),
            name: label,
        })
    }
    pub fn name(&self) -> &str {
        match self {
            Self::Whatsapp => "WhatsApp",
            Self::Codex => "Codex",
            Self::App { name, .. } => name,
        }
    }
    pub fn id(&self) -> &str {
        match self {
            Self::Whatsapp => SOURCES[0],
            Self::Codex => SOURCES[1],
            Self::App { id, .. } => id,
        }
    }
}

// Resolve only entries that expose a System.AppUserModel.ID. Shortcuts without a
// usable ID will instead be discovered on their first notification.
pub fn installed_apps() -> Result<Vec<Source>> {
    use crate::system::owned_string;
    use windows::{core::w, Win32::UI::Shell::*};
    let _apartment = media::Apartment::new()?;
    let mut sources = Vec::new();
    unsafe {
        let mut key = Default::default();
        PropertiesSystem::PSGetPropertyKeyFromName(w!("System.AppUserModel.ID"), &mut key)?;
        let root: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None)?;
        let entries: IEnumShellItems = root.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut slot = [None];
            entries.Next(&mut slot, None)?;
            let Some(item) = slot[0].take() else { break };
            let Ok(item) = item.cast::<IShellItem2>() else {
                continue;
            };
            let Ok(id) = item.GetString(&key).and_then(|s| owned_string(s)) else {
                continue;
            };
            let Ok(name) = item
                .GetDisplayName(SIGDN_NORMALDISPLAY)
                .and_then(|s| owned_string(s))
            else {
                continue;
            };
            if let Some(source) = Source::identify(&id, &name) {
                sources.push(source);
            }
        }
    }
    Ok(sources)
}

#[derive(Default)]
pub struct Catalog {
    pub loaded: bool,
    sources: BTreeMap<String, Source>,
    notified: HashSet<String>,
    pub recent: Option<String>,
}
impl Catalog {
    pub fn add(&mut self, sources: impl IntoIterator<Item = Source>) {
        for s in sources {
            self.sources.entry(s.id().to_owned()).or_insert(s);
        }
    }
    pub fn known(&self, id: &str) -> bool {
        self.notified.contains(id)
    }
    pub fn discover(&mut self, sources: impl IntoIterator<Item = Source>) {
        for source in sources {
            self.notified.insert(source.id().to_owned());
            self.sources.insert(source.id().to_owned(), source);
        }
    }
    pub fn observe(&mut self, source: Source) {
        self.recent = Some(source.id().to_owned());
        self.discover([source]);
    }
    pub fn ordered(&self, rules: &Rules, first: Option<&str>) -> Vec<Source> {
        let mut apps = self.sources.clone();
        for s in [Source::Whatsapp, Source::Codex] {
            apps.insert(s.id().to_owned(), s);
        }
        for key in rules.0.keys() {
            if let Some(s) = Source::identify(key, "") {
                apps.entry(s.id().to_owned()).or_insert(s);
            }
        }
        let mut apps = apps.into_values().collect::<Vec<_>>();
        apps.sort_by_cached_key(|s| {
            (
                Some(s.id()) != first,
                matches!(s, Source::App { .. }),
                !self.known(s.id()),
                s.name().to_lowercase(),
            )
        });
        apps
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Message,
    Complete,
    Attention,
    Other,
}

fn classify(text: &str) -> Kind {
    let lower = text.to_lowercase();
    if [
        "approval required",
        "approval needed",
        "needs approval",
        "requires approval",
        "needs your approval",
        "waiting for approval",
        "needs your input",
        "needs input",
        "waiting for your input",
        "needs your attention",
        "aguardando aprovação",
        "precisa de aprovação",
        "precisa da sua aprovação",
        "precisa da sua autorização",
        "requer aprovação",
        "aprovação necessária",
        "precisa da sua resposta",
        "aguardando sua resposta",
        "precisa da sua atenção",
    ]
    .iter()
    .any(|term| lower.contains(term))
    {
        return Kind::Attention;
    }
    if [
        "task completed",
        "task complete",
        "task finished",
        "turn completed",
        "turn complete",
        "finished working",
        "finished responding",
        "resposta pronta",
        "tarefa concluída",
        "tarefa finalizada",
        "concluiu a tarefa",
        "terminou de responder",
        "terminou de trabalhar",
    ]
    .iter()
    .any(|term| lower.contains(term))
        && ![
            "failed",
            "not completed",
            "não concluída",
            "falhou",
            "não foi concluída",
        ]
        .iter()
        .any(|term| lower.contains(term))
    {
        Kind::Complete
    } else {
        Kind::Other
    }
}

fn clean(text: &str) -> String {
    text.chars()
        .take(256)
        .filter(|c| !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\0'))
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone)]
pub struct Alert {
    pub local: Option<Local>,
    pub source: Source,
    pub kind: Kind,
    pub icon: Option<Arc<Cover>>,
    pub count: u32,
    pub detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Local {
    Timer,
    Game,
    Heat,
    Battery(crate::system::peripherals::Kind),
    Bluetooth,
    Volume(u8, bool, u8),
    Download,
    Update,
}
impl Alert {
    pub fn battery(kind: crate::system::peripherals::Kind, name: &str, percent: u8) -> Self {
        Self::local(
            Local::Battery(kind),
            name,
            &tr_format!("Bateria baixa   ·   {percent}%", percent = percent),
        )
    }

    pub fn local(kind: Local, title: &str, detail: &str) -> Self {
        Self {
            local: Some(kind),
            source: Source::App {
                id: String::new(),
                name: title.into(),
            },
            kind: Kind::Other,
            detail: detail.into(),
            count: 1,
            icon: None,
        }
    }
    fn new(source: Source, title: &str, body: &str, preview: bool) -> Self {
        let kind = match source {
            Source::Whatsapp => Kind::Message,
            Source::Codex => classify(&format!("{title} {body}")),
            Source::App { .. } => Kind::Other,
        };
        let detail = if preview && matches!(kind, Kind::Other | Kind::Message) {
            let title = clean(title);
            let body = clean(body);
            if title.is_empty()
                || title.eq_ignore_ascii_case(source.name())
                || title.eq_ignore_ascii_case("ChatGPT")
            {
                body
            } else if body.is_empty() || title == body {
                title
            } else {
                format!("{title} · {body}")
            }
        } else {
            String::new()
        };
        Self {
            source,
            local: None,
            kind,
            icon: None,
            count: 1,
            detail,
        }
    }
    pub fn duration(&self) -> Duration {
        if let Some(local) = self.local {
            return Duration::from_millis(match local {
                Local::Game => 7500,
                Local::Volume(..) => 1500,
                _ => 3800,
            });
        }
        Duration::from_secs(match self.kind {
            Kind::Message => 3,
            Kind::Attention => 6,
            _ => 4,
        })
    }
    pub fn subtitle(&self) -> String {
        if self.count == 1
            && !self.detail.is_empty()
            && matches!(self.kind, Kind::Message | Kind::Other)
        {
            return self.detail.clone();
        }
        self.kind.description(self.count)
    }
    pub fn demo(kind: Kind) -> Self {
        let source = if kind == Kind::Message {
            Source::Whatsapp
        } else {
            Source::Codex
        };
        let mut item = Self::new(source, "", "", false);
        item.kind = kind;
        item
    }
    fn matches(&self, other: &Self) -> bool {
        self.local.is_none()
            && other.local.is_none()
            && self.kind == other.kind
            && self.source.id() == other.source.id()
    }
    fn merge(&mut self, other: &Self) {
        self.count = self.count.saturating_add(other.count);
        self.detail.clear();
    }
}

impl Kind {
    fn description(self, count: u32) -> String {
        if count > 1 {
            return match self {
                Kind::Attention => tr_format!("{count} pedidos de atenção", count = count),
                Kind::Complete => tr_format!("{count} tarefas concluídas", count = count),
                Kind::Message => tr_format!("{count} novas mensagens", count = count),
                Kind::Other => tr_format!("{count} novas notificações", count = count),
            };
        }
        match self {
            Kind::Message => tr("Nova mensagem"),
            Kind::Complete => tr("Tarefa concluída"),
            Kind::Attention => tr("Precisa da sua atenção"),
            Kind::Other => tr("Nova notificação"),
        }
        .into()
    }
}

// No toast text, bitmap or notification handle survives in the session history.
pub struct Recent {
    pub source: Source,
    pub(crate) kind: Kind,
    time: crate::clock::Reading,
    count: u32,
}
impl Recent {
    pub fn description(&self) -> String {
        format!(
            "{:02}:{:02}   ·   {}",
            self.time.hour,
            self.time.minute,
            self.kind.description(self.count)
        )
    }
}

#[derive(Default)]
pub struct History(VecDeque<Recent>);
impl History {
    pub fn entries(&self) -> impl Iterator<Item = &Recent> {
        self.0.iter()
    }
    pub fn record(&mut self, alert: &Alert, time: crate::clock::Reading) {
        if alert.local.is_some() {
            return;
        }
        if let Some(last) = self.0.front_mut() {
            if last.source.id() == alert.source.id() && last.kind == alert.kind && last.time == time
            {
                last.count = last.count.saturating_add(alert.count);
                return;
            }
        }
        self.0.truncate(19);
        self.0.push_front(Recent {
            source: alert.source.clone(),
            kind: alert.kind,
            time,
            count: alert.count,
        });
    }
    pub fn filter(&mut self, options: Options, rules: &Rules) {
        self.0
            .retain(|item| options.enabled && rules.allows(options, item.source.id()));
    }
    pub fn clear(&mut self) {
        self.0.clear();
    }
}

// Keep separate bursts for different apps. Never extend the active deadline.
#[derive(Default)]
pub struct Queue {
    pending: VecDeque<(Instant, Alert)>,
}
impl Queue {
    pub fn push(&mut self, now: Instant, alert: Alert) {
        if self.pending.len() >= 32 {
            self.pending.pop_back();
        }
        if let Some((at, group)) = self.pending.iter_mut().find(|(_, a)| a.matches(&alert)) {
            if now.saturating_duration_since(*at) > Duration::from_secs(12) {
                *group = alert;
            } else {
                group.merge(&alert);
            }
            *at = now;
        } else if alert.kind == Kind::Attention {
            self.pending.push_front((now, alert));
        } else {
            self.pending.push_back((now, alert));
        }
    }
    pub fn pop(&mut self, now: Instant) -> Option<Alert> {
        while let Some((at, item)) = self.pending.pop_front() {
            if now.saturating_duration_since(at) <= Duration::from_secs(12) {
                return Some(item);
            }
        }
        None
    }
    pub fn filter(&mut self, options: Options, rules: &Rules) {
        self.pending
            .retain(|(_, item)| item.local.is_some() || rules.allows(options, item.source.id()));
    }
    pub fn keep_local(&mut self) {
        self.pending.retain(|(_, item)| item.local.is_some());
    }
    pub fn clear(&mut self) {
        self.pending.clear();
    }
}

pub struct Showing {
    pub item: Alert,
    pub started: Instant,
}
impl Showing {
    pub fn volume_position(&self, now: Instant) -> Option<f32> {
        let Some(Local::Volume(value, muted, from)) = self.item.local else {
            return None;
        };
        let elapsed = now.saturating_duration_since(self.started).as_secs_f32();
        let goal = if muted { 0.0 } else { value as f32 };
        Some((goal + (from as f32 - goal) * (1. - (elapsed / 0.27).min(1.)).powi(3)) * 0.01)
    }
    pub fn remaining(&self, now: Instant) -> f32 {
        (1.0 - now.saturating_duration_since(self.started).as_secs_f32()
            / self.item.duration().as_secs_f32())
        .clamp(0.0, 1.0)
    }
    pub fn group(&mut self, other: &Alert) -> bool {
        if !self.item.matches(other) {
            return false;
        }
        self.item.merge(other);
        true
    }
}

pub fn installed_icon(source: &Source) -> Option<Arc<Cover>> {
    AppInfo::GetFromAppUserModelId(&HSTRING::from(source.id()))
        .and_then(|info| logo(&info))
        .ok()
        .map(Arc::new)
}

fn toast_text(item: &UserNotification) -> Result<(String, String)> {
    let texts = item
        .Notification()?
        .Visual()?
        .GetBinding(&KnownNotificationBindings::ToastGeneric()?)?
        .GetTextElements()?;
    let get = |i| {
        texts
            .GetAt(i)
            .and_then(|v| v.Text())
            .map(|s| s.to_string_lossy())
            .unwrap_or_default()
    };
    Ok((get(0), get(1)))
}

#[derive(Default)]
struct Seen {
    recent: HashSet<(u32, i64)>,
    ready: bool,
}

impl Seen {
    fn new_entries(&mut self, keys: &[(u32, i64)], now: i64) -> Vec<usize> {
        let mut current = HashSet::with_capacity(keys.len());
        let mut fresh = Vec::new();
        for (index, &key) in keys.iter().enumerate() {
            if current.insert(key)
                && self.ready
                && !self.recent.contains(&key)
                && (-20_000_000..=120_000_000).contains(&now.saturating_sub(key.1))
            {
                fresh.push(index);
            }
        }
        self.ready = true;
        self.recent = current;
        fresh.sort_by_key(|&i| keys[i].1);
        fresh
    }
}

fn ticks() -> i64 {
    116_444_736_000_000_000
        + (SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
            / 100) as i64
}

type Filters = Arc<RwLock<(Options, Rules, bool)>>;

#[derive(Default)]
struct Scan {
    seen: Seen,
    icons: HashMap<String, Option<Arc<Cover>>>,
}

fn scan(listener: &Listener, state: &mut Scan, filters: &Filters) -> Result<Vec<Update>> {
    let list = media::wait(listener.GetNotificationsAsync(NotificationKinds::Toast)?)?;
    let size = list.Size()?;
    let mut keys = Vec::with_capacity(size as usize);
    for i in 0..size {
        let item = list.GetAt(i)?;
        keys.push((item.Id()?, item.CreationTime()?.UniversalTime));
    }
    let mut alerts = Vec::new();
    let initial = !state.seen.ready;
    let fresh = state.seen.new_entries(&keys, ticks());
    if !filters.read().unwrap().0.active() {
        return Ok(alerts);
    }
    let indices = if initial {
        (0..keys.len()).collect()
    } else {
        fresh
    };
    let mut discovered = BTreeMap::new();
    for index in indices {
        let Ok(item) = list.GetAt(index as u32) else {
            continue;
        };
        let Ok(info) = item.AppInfo() else { continue };
        let Ok(id) = info.AppUserModelId() else {
            continue;
        };
        let id = id.to_string_lossy();
        if !valid_id(&id) {
            continue;
        }
        let (allowed, preview, history_only) = {
            let filters = filters.read().unwrap();
            let (opts, rules, history_only) = &*filters;
            (
                opts.enabled && rules.allows(*opts, &id),
                opts.preview && !history_only,
                *history_only,
            )
        };
        let name = info
            .DisplayInfo()
            .and_then(|d| d.DisplayName())
            .map(|n| n.to_string_lossy())
            .unwrap_or_default();
        let Some(source) = Source::identify(&id, &name) else {
            continue;
        };
        // Existing notifications only contribute source identities, never a replay.
        if initial || !allowed {
            discovered.insert(source.id().to_owned(), source);
            continue;
        }
        let (title, body) = if preview || source == Source::Codex {
            toast_text(&item).unwrap_or_default()
        } else {
            Default::default()
        };
        let mut alert = Alert::new(source, &title, &body, preview);
        if !history_only {
            if state.icons.len() >= 24 {
                state.icons.clear();
            }
            let icon = state
                .icons
                .entry(alert.source.id().to_owned())
                .or_insert_with(|| logo(&info).ok().map(Arc::new));
            alert.icon.clone_from(icon);
        }
        alerts.push(Update::New(alert));
    }
    if !discovered.is_empty() {
        alerts.push(Update::Sources(discovered.into_values().collect()));
    }
    Ok(alerts)
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Status {
    #[default]
    Off,
    Starting,
    Paused,
    Events,
    Poll,
    Denied,
    Failed,
}

impl Status {
    fn interval(self, cost: Duration, recent: bool) -> Duration {
        match self {
            Self::Events => Duration::from_secs(30),
            Self::Failed => Duration::from_secs(15),
            // Back off only on costly Windows snapshots during quiet periods.
            Self::Poll if !recent && cost >= Duration::from_millis(40) => QUIET_POLL,
            _ => POLL,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => tr("Desativadas"),
            Self::Paused => tr("Pausadas · silêncio em tela cheia"),
            Self::Starting => tr("Conectando ao Windows…"),
            Self::Events => tr("Ativas por eventos"),
            Self::Poll => tr("Ativas · pausas de 750–1250 ms"),
            Self::Denied => tr("Sem permissão do Windows"),
            Self::Failed => tr("Leitura indisponível"),
        }
    }
}

pub enum Update {
    State(Status),
    New(Alert),
    Sources(Vec<Source>),
}

fn wake(hwnd: usize, msg: u32) {
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as *mut _)), msg, WPARAM(0), LPARAM(0));
    }
}

pub fn request(hwnd: HWND) -> Result<()> {
    let hwnd = hwnd.0 as usize;
    let listener = Listener::Current()?;
    if listener.GetAccessStatus()? == Access::Allowed {
        wake(hwnd, PERMISSION);
        return Ok(());
    }
    let op = listener.RequestAccessAsync()?;
    op.SetCompleted(&windows_future::AsyncOperationCompletedHandler::new(
        move |_, _| {
            wake(hwnd, PERMISSION);
            Ok(())
        },
    ))
}

pub struct Watch {
    filters: Filters,
    pub updates: mpsc::Receiver<Update>,
    stop: mpsc::Sender<bool>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.stop.send(true);
    }
}

// Only the worker waits for a slot. A revoked permission must reach the UI even after a burst.
fn enqueue(out: &mpsc::SyncSender<Update>, change: Update) -> bool {
    match change {
        Update::State(_) => out.send(change).is_ok(),
        _ => out.try_send(change).is_ok(),
    }
}

impl Watch {
    pub fn configure(&self, options: Options, rules: &Rules, history_only: bool) {
        *self.filters.write().unwrap() = (options, rules.clone(), history_only);
    }
    pub fn start(
        hwnd: HWND,
        options: Options,
        rules: Rules,
        history_only: bool,
    ) -> std::io::Result<Self> {
        let filters = Arc::new(RwLock::new((options, rules, history_only)));
        let shared = filters.clone();
        let (stop, commands) = mpsc::channel();
        let tx = stop.clone();
        let (out, updates) = mpsc::sync_channel(32);
        let hwnd = hwnd.0 as usize;
        std::thread::Builder::new()
            .name("ilha-avisos".into())
            .spawn(move || {
                let publish = |change| {
                    if enqueue(&out, change) {
                        wake(hwnd, CHANGED);
                    }
                };
                if observe(shared, tx, commands, &publish).is_err() {
                    publish(Update::State(Status::Failed));
                }
            })?;
        Ok(Self {
            updates,
            stop,
            filters,
        })
    }
}

fn observe(
    filters: Filters,
    tx: mpsc::Sender<bool>,
    commands: mpsc::Receiver<bool>,
    publish: &impl Fn(Update),
) -> Result<()> {
    let _apartment = media::Apartment::new()?;
    let listener = Listener::Current()?;
    let mut state = Scan::default();
    let mut prior = Status::Starting;
    let mut fast_until = Instant::now();
    if listener.GetAccessStatus()? != Access::Allowed {
        publish(Update::State(Status::Denied));
        return Ok(());
    }
    let token = listener
        .NotificationChanged(&Handler::new(move |_, args| {
            if args.as_ref().and_then(|event| event.ChangeKind().ok())
                == Some(windows::UI::Notifications::UserNotificationChangedKind::Added)
            {
                let _ = tx.send(false);
            }
            Ok(())
        }))
        .ok();
    loop {
        let started = Instant::now();
        let mut alerts = Vec::new();
        let status = match listener.GetAccessStatus() {
            Ok(Access::Allowed) => match scan(&listener, &mut state, &filters) {
                Ok(batch) => {
                    alerts = batch;
                    if token.is_some() {
                        Status::Events
                    } else {
                        Status::Poll
                    }
                }
                Err(_) => Status::Failed,
            },
            Ok(_) => Status::Denied,
            Err(_) => Status::Failed,
        };
        if prior != status {
            publish(Update::State(status));
            prior = status;
        }
        if status == Status::Denied {
            break;
        }
        let now = Instant::now();
        for update in alerts {
            if matches!(update, Update::New(_)) {
                fast_until = now + BURST;
            }
            publish(update);
        }
        let interval = status.interval(now.duration_since(started), now < fast_until);
        match commands.recv_timeout(interval) {
            Ok(true) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(false) => {
                // Fold event bursts into a single WinRT snapshot.
                std::thread::sleep(Duration::from_millis(75));
                if commands.try_iter().any(|stop| stop) {
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
    if let Some(t) = token {
        let _ = listener.RemoveNotificationChanged(t);
    }
    Ok(())
}

pub fn measure() -> Result<()> {
    let listener = Listener::Current()?;
    if listener.GetAccessStatus()? != Access::Allowed {
        return Err(windows::core::Error::from_hresult(
            windows::Win32::Foundation::E_ACCESSDENIED,
        ));
    }
    let mut state = Scan::default();
    let filters = Filters::default();
    let mut times = Vec::new();
    for i in 0..7 {
        let start = Instant::now();
        // Listener disabled in this probe. Only IDs and timestamps are examined.
        scan(&listener, &mut state, &filters)?;
        times.push(start.elapsed().as_secs_f64() * 1000.0);
        if i < 6 {
            std::thread::sleep(POLL);
        }
    }
    times.sort_by(f64::total_cmp);
    println!(
        "Windows: sete consultas de metadados, pausa de {} ms, sem ler conteúdo. Mediana {:.3} ms, máximo {:.3} ms.",
        POLL.as_millis(), times[3], times[6]
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn revocation_keeps_only_local_alerts() {
        let mut queue = Queue::default();
        let now = Instant::now();
        queue.push(now, Alert::demo(Kind::Message));
        queue.push(now, Alert::local(Local::Heat, "CPU", "90°"));
        queue.keep_local();
        assert!(matches!(queue.pop(now).unwrap().local, Some(Local::Heat)));
        assert!(queue.pop(now).is_none());
    }

    #[test]
    fn revoked_access_survives_a_full_queue() {
        let (out, rx) = mpsc::sync_channel(1);
        assert!(enqueue(&out, Update::Sources(vec![])));
        assert!(!enqueue(&out, Update::Sources(vec![])));
        let worker = std::thread::spawn(move || enqueue(&out, Update::State(Status::Denied)));
        assert!(matches!(rx.recv().unwrap(), Update::Sources(_)));
        assert!(worker.join().unwrap());
        assert!(matches!(rx.recv().unwrap(), Update::State(Status::Denied)));
    }

    #[test]
    fn history_has_only_recent_permitted_metadata() {
        let mut history = History::default();
        let mut time = crate::clock::Reading::now().0;
        time.hour = 8;
        let item = Alert::new(
            Source::Whatsapp,
            "Nome confidencial",
            "Mensagem privada",
            true,
        );
        for minute in 0..25 {
            time.minute = minute;
            history.record(&item, time);
        }
        history.record(&item, time);
        history.record(&Alert::local(Local::Heat, "CPU", "Calor"), time);
        assert_eq!(history.entries().count(), 20);
        assert_eq!(
            history.entries().next().unwrap().description(),
            "08:24   ·   2 novas mensagens"
        );
        assert_eq!(
            history.entries().last().unwrap().description(),
            "08:05   ·   Nova mensagem"
        );
        history.record(&Alert::demo(Kind::Complete), time);
        let rules = Rules::default();
        history.filter(
            Options {
                enabled: true,
                whatsapp: false,
                ..Default::default()
            },
            &rules,
        );
        assert_eq!(history.entries().count(), 1);
        assert_eq!(history.entries().next().unwrap().source, Source::Codex);
        history.filter(Options::default(), &rules);
        assert_eq!(history.entries().count(), 0);
    }

    #[test]
    fn only_expensive_quiet_polls_back_off() {
        let slow = Duration::from_millis(80);
        assert_eq!(
            Status::Poll.interval(Duration::from_millis(15), false),
            POLL
        );
        assert_eq!(Status::Poll.interval(slow, false), QUIET_POLL);
        assert_eq!(Status::Poll.interval(slow, true), POLL);
        assert_eq!(
            Status::Events.interval(slow, false),
            Duration::from_secs(30)
        );
        assert_eq!(Status::Failed.interval(slow, true), Duration::from_secs(15));
    }

    #[test]
    fn displayed_poll_interval_matches_the_listener() {
        assert!(Status::Poll.label().ends_with(&format!(
            "{}–{} ms",
            POLL.as_millis(),
            QUIET_POLL.as_millis()
        )));
        assert!(!Status::Events.label().contains("ms"));
    }

    #[test]
    fn known_apps_use_exact_ids_and_privacy_is_default() {
        let mut opts = Options::default();
        assert!(!opts.active() && !opts.preview);
        opts.enabled = true;
        assert_eq!(
            Source::from_id(&SOURCES[1].to_lowercase()),
            Some(Source::Codex)
        );
        assert_eq!(Source::from_id(SOURCES[0]), Some(Source::Whatsapp));
        assert_eq!(Source::from_id("OpenAI.Codex_2p2nqsd0c76g0!App.fake"), None);
        assert_eq!(Source::from_id("WhatsApp"), None);
        opts.whatsapp = false;
        let rules = Rules::default();
        assert!(
            !rules.allows(opts, Source::Whatsapp.id()) && rules.allows(opts, Source::Codex.id())
        );
        let item = Alert::new(Source::Whatsapp, "Teste", "Texto privado", false);
        assert_eq!(item.subtitle(), "Nova mensagem");
        assert!(item.detail.is_empty());
        let item = Alert::new(Source::Whatsapp, "Teste", "Olá\r\nmundo", true);
        assert_eq!(item.subtitle(), "Teste · Olá mundo");
    }

    #[test]
    fn explicit_choices_survive_policy_changes_and_name_collisions() {
        let mut opts = Options::default();
        let mut rules = Rules::default();
        let a = Source::identify("app.A", "Codex").unwrap();
        let b = Source::identify("app.B", "Codex").unwrap();
        assert!(rules.allows(opts, a.id()));
        rules.set(&mut opts, "App.A", false);
        rules.set(&mut opts, "app.B", true);
        rules.set(&mut opts, "bad\nalerts=true", true);
        assert_eq!(rules.0.len(), 2);
        assert!(opts.codex);
        opts.new_apps = false;
        assert!(!rules.allows(opts, "app.C") && rules.allows(opts, b.id()));
        opts.new_apps = true;
        assert!(!rules.allows(opts, a.id()));
        let mut catalog = Catalog::default();
        catalog.add([a.clone(), b.clone(), b.clone()]);
        assert!(!catalog.known(a.id()));
        catalog.discover([a.clone()]);
        assert!(catalog.known(a.id()) && catalog.recent.is_none());
        catalog.observe(b.clone());
        let list = catalog.ordered(&rules, catalog.recent.as_deref());
        assert_eq!(list.len(), 4);
        assert_eq!(list[0], b);
        let mut queue = Queue::default();
        let now = Instant::now();
        for source in [a, b.clone()] {
            let a = Alert::new(source, "Task completed", "private", false);
            assert_eq!(a.subtitle(), "Nova notificação");
            queue.push(now, a);
        }
        queue.filter(opts, &rules);
        let shown = queue.pop(now).unwrap();
        assert_eq!(shown.source, b);
        assert_eq!(shown.count, 1);
        assert!(queue.pop(now).is_none());
    }

    #[test]
    fn skip_history_duplicate_snapshots_and_expired_items() {
        let mut s = Seen::default();
        let t = 300_000_000;
        let a = (1, t);
        let b = (2, t + 2);
        assert!(s.new_entries(&[a], t).is_empty());
        assert_eq!(s.new_entries(&[b, a, b, (9, 1)], t + 3), [0]);
        assert!(s.new_entries(&[b], t + 4).is_empty());
        assert_eq!(s.new_entries(&[(2, t + 5)], t + 6), [0]);
    }

    #[test]
    fn codex_has_neutral_fallback_and_different_display_times() {
        for (s, kind, seconds) in [
            ("Approval required", Kind::Attention, 6),
            ("Precisa da sua resposta", Kind::Attention, 6),
            ("Task completed", Kind::Complete, 4),
            ("Tarefa concluída", Kind::Complete, 4),
            ("Task failed", Kind::Other, 4),
            ("Nova atividade", Kind::Other, 4),
        ] {
            let a = Alert::new(Source::Codex, "Codex", s, false);
            assert_eq!(a.kind, kind);
            assert_eq!(a.duration().as_secs(), seconds);
            assert!(a.detail.is_empty());
        }
    }

    #[test]
    fn group_bursts_without_extending_time_and_expire_queue() {
        let now = Instant::now();
        let alert = Alert::demo(Kind::Message);
        let mut active = Showing {
            item: alert.clone(),
            started: now,
        };
        for _ in 0..4 {
            assert!(active.group(&alert));
        }
        assert_eq!(active.item.subtitle(), "5 novas mensagens");
        assert_eq!(active.remaining(now + Duration::from_secs(3)), 0.0);
        let mut q = Queue::default();
        q.push(now, alert.clone());
        q.push(now, alert);
        q.push(now, Alert::demo(Kind::Attention));
        assert_eq!(q.pop(now).unwrap().kind, Kind::Attention);
        assert!(q.pop(now + Duration::from_secs(13)).is_none());
    }
}
