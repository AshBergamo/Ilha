use crate::i18n::tr;
use crate::model::{Action, Cover, Music, Progress};
use std::{
    cmp::Reverse,
    sync::{
        atomic::{AtomicU64, Ordering::SeqCst},
        mpsc, Arc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows::{
    core::{Error, Result, RuntimeType, HRESULT},
    Foundation::TypedEventHandler,
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Playback,
    },
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        Graphics::Imaging::*,
        System::{
            Com::{CoCreateInstance, IStream, CLSCTX_INPROC_SERVER},
            WinRT::*,
        },
        UI::WindowsAndMessaging::PostMessageW,
    },
};
use windows_future::{AsyncOperationCompletedHandler, IAsyncOperation};

pub const MUSIC_CHANGED: u32 = 0x8003;
const DEBOUNCE: Duration = Duration::from_millis(95);
const TIMEOUT: Duration = Duration::from_millis(1500);

pub(crate) struct Apartment;

impl Apartment {
    pub(crate) fn new() -> Result<Self> {
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED)?;
        }
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            RoUninitialize();
        }
    }
}

pub(crate) fn wait<T: RuntimeType + 'static>(op: IAsyncOperation<T>) -> Result<T> {
    let (tx, rx) = mpsc::channel();
    op.SetCompleted(&AsyncOperationCompletedHandler::new(move |_, _| {
        let _ = tx.send(());
        Ok(())
    }))?;
    match rx.recv_timeout(TIMEOUT) {
        Ok(()) => op.GetResults(),
        Err(_) => {
            let _ = op.Cancel();
            Err(Error::from_hresult(HRESULT(0x800705b4u32 as i32)))
        }
    }
}

pub(crate) fn is_spotify(id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    id == "spotify"
        || id.starts_with("spotifyab.spotifymusic_")
        || id.rsplit(['\\', '/']).next() == Some("spotify.exe")
}

pub fn probe() -> Result<()> {
    let manager = wait(Manager::RequestAsync()?)?;
    let sessions = manager.GetSessions()?;
    let mut spotify = 0;
    let mut other_playing = 0;
    let mut spotify_playing = 0;
    for index in 0..sessions.Size()? {
        let session = sessions.GetAt(index)?;
        let id = session.SourceAppUserModelId()?.to_string_lossy();
        let playing = is_playing(&session);
        if is_spotify(&id) {
            spotify += 1;
            spotify_playing += u32::from(playing);
        } else {
            other_playing += u32::from(playing);
        }
    }
    println!("GSMTC: {} sessões, Spotify={spotify}, Spotify reproduzindo={spotify_playing}, outras reproduzindo={other_playing}.", sessions.Size()?);
    Ok(())
}

pub enum Update {
    State(Music),
    Cover(Music),
}

enum Signal {
    Refresh,
    Action(Action, u64),
    Seek(Music, f32),
    Exit,
}

struct Subscription {
    session: Session,
    id: u64,
    source: String,
    spotify: bool,
    revision: Arc<AtomicU64>,
    media: Option<i64>,
    playback: Option<i64>,
    timeline: Option<i64>,
}

impl Subscription {
    fn new(session: Session, id: u64, tx: &mpsc::Sender<Signal>) -> Self {
        let source = session
            .SourceAppUserModelId()
            .map(|name| name.to_string_lossy())
            .unwrap_or_default();
        let revision = Arc::new(AtomicU64::new(1));
        let metadata_revision = revision.clone();
        let metadata_tx = tx.clone();
        let media = session
            .MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                metadata_revision.fetch_add(1, SeqCst);
                let _ = metadata_tx.send(Signal::Refresh);
                Ok(())
            }))
            .ok();
        let playback_tx = tx.clone();
        let playback = session
            .PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                let _ = playback_tx.send(Signal::Refresh);
                Ok(())
            }))
            .ok();
        Self {
            session,
            id,
            spotify: is_spotify(&source),
            source,
            revision,
            media,
            playback,
            timeline: None,
        }
    }

    fn timeline(&mut self, tx: &mpsc::Sender<Signal>, listen: bool) {
        if listen && self.timeline.is_none() {
            let tx = tx.clone();
            self.timeline = self
                .session
                .TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                    let _ = tx.send(Signal::Refresh);
                    Ok(())
                }))
                .ok();
        } else if !listen {
            if let Some(token) = self.timeline.take() {
                let _ = self.session.RemoveTimelinePropertiesChanged(token);
            }
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(token) = self.media {
            let _ = self.session.RemoveMediaPropertiesChanged(token);
        }
        if let Some(token) = self.playback {
            let _ = self.session.RemovePlaybackInfoChanged(token);
        }
        if let Some(token) = self.timeline {
            let _ = self.session.RemoveTimelinePropertiesChanged(token);
        }
    }
}

fn is_playing(session: &Session) -> bool {
    session
        .GetPlaybackInfo()
        .and_then(|info| info.PlaybackStatus())
        == Ok(Playback::Playing)
}

fn session_rank(
    playing: bool,
    spotify: bool,
    windows_current: bool,
    previous: bool,
) -> (bool, bool, bool, bool) {
    (playing, spotify, windows_current, previous)
}

fn sessions(manager: &Manager) -> Result<Vec<Session>> {
    let sessions = manager.GetSessions()?;
    (0..sessions.Size()?)
        .map(|index| sessions.GetAt(index))
        .collect()
}

fn timeline(session: &Session, playing: bool) -> Option<Progress> {
    const UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;
    let state = session.GetTimelineProperties().ok()?;
    let start = state.StartTime().ok()?.Duration;
    let ticks = state.EndTime().ok()?.Duration.checked_sub(start)?;
    if ticks <= 0 {
        return None;
    }
    let normal = state
        .Position()
        .ok()?
        .Duration
        .saturating_sub(start)
        .clamp(0, ticks);
    let since_reported = if playing {
        let reported = state.LastUpdatedTime().ok().map(|time| time.UniversalTime);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|d| i64::try_from(d.as_nanos() / 100).ok())
            .and_then(|elapsed| UNIX_EPOCH_TICKS.checked_add(elapsed));
        match (reported, now) {
            (Some(then), Some(now)) if then >= UNIX_EPOCH_TICKS => now.saturating_sub(then).max(0),
            _ => 0,
        }
    } else {
        0
    };
    let position = normal.saturating_add(since_reported).min(ticks);
    let duration = |value: i64| Duration::from_nanos((value as u64).saturating_mul(100));
    Some(Progress {
        position: duration(position),
        duration: duration(ticks),
        observed: Instant::now(),
    })
}

fn cover(properties: &Properties) -> Result<Cover> {
    decode_image(properties.Thumbnail()?)
}

pub(crate) fn decode_image(
    source: windows::Storage::Streams::IRandomAccessStreamReference,
) -> Result<Cover> {
    let stream = wait(source.OpenReadAsync()?)?;
    unsafe {
        let stream: IStream = CreateStreamOverRandomAccessStream(&stream)?;
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder = factory.CreateDecoderFromStream(
            &stream,
            std::ptr::null(),
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = decoder.GetFrame(0)?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height)?;
        if width.max(height) > 4096 || width.min(height) == 0 {
            return Err(Error::from_hresult(HRESULT(0x80070057u32 as i32)));
        }
        let edge = width.max(height);
        width = (width * 96 / edge).max(1);
        height = (height * 96 / edge).max(1);
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(&frame, width, height, WICBitmapInterpolationModeFant)?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let mut pixels = vec![0; (width * height * 4) as usize];
        converter.CopyPixels(std::ptr::null(), width * 4, &mut pixels)?;
        Ok(Cover {
            width,
            height,
            pixels,
        })
    }
}

fn playback(session: &Session, music: &mut Music) {
    music.playing = false;
    music.previous = false;
    music.toggle = false;
    music.next = false;
    music.seek = false;
    if let Ok(info) = session.GetPlaybackInfo() {
        music.playing = info
            .PlaybackStatus()
            .is_ok_and(|status| status == Playback::Playing);
        if let Ok(controls) = info.Controls() {
            music.previous = controls.IsPreviousEnabled().unwrap_or(false);
            music.next = controls.IsNextEnabled().unwrap_or(false);
            music.seek = controls.IsPlaybackPositionEnabled().unwrap_or(false);
            music.toggle = controls.IsPlayPauseToggleEnabled().unwrap_or(false)
                || if music.playing {
                    controls.IsPauseEnabled().unwrap_or(false)
                } else {
                    controls.IsPlayEnabled().unwrap_or(false)
                };
        }
    }
}

fn seek_ticks(start: i64, end: i64, fraction: f32) -> Option<i64> {
    let span = end.checked_sub(start)?;
    if span <= 0 || !(0.0..=1.0).contains(&fraction) {
        return None;
    }
    start.checked_add(((span as f64 * f64::from(fraction)).round() as i64).min(span))
}

fn seek(session: &Session, fraction: f32) -> Result<()> {
    if session
        .GetPlaybackInfo()?
        .Controls()?
        .IsPlaybackPositionEnabled()?
    {
        let timeline = session.GetTimelineProperties()?;
        let Some(position) = seek_ticks(
            timeline.StartTime()?.Duration,
            timeline.EndTime()?.Duration,
            fraction,
        ) else {
            return Ok(());
        };
        let min = timeline.MinSeekTime()?.Duration;
        let max = timeline.MaxSeekTime()?.Duration;
        let position = if max > min {
            position.clamp(min, max)
        } else {
            position
        };
        if !wait(session.TryChangePlaybackPositionAsync(position)?)? {
            eprintln!("{}", tr("A sessão recusou a posição solicitada."));
        }
    }
    Ok(())
}

fn dispatch(session: &Session, action: Action) -> Result<()> {
    let info = session.GetPlaybackInfo()?;
    let controls = info.Controls()?;
    let op = match action {
        Action::Previous if controls.IsPreviousEnabled()? => session.TrySkipPreviousAsync()?,
        Action::Next if controls.IsNextEnabled()? => session.TrySkipNextAsync()?,
        Action::Toggle if controls.IsPlayPauseToggleEnabled()? => {
            session.TryTogglePlayPauseAsync()?
        }
        Action::Toggle => {
            if info.PlaybackStatus()? == Playback::Playing && controls.IsPauseEnabled()? {
                session.TryPauseAsync()?
            } else if info.PlaybackStatus()? != Playback::Playing && controls.IsPlayEnabled()? {
                session.TryPlayAsync()?
            } else {
                return Ok(());
            }
        }
        _ => return Ok(()),
    };
    op.when(|result| {
        if !matches!(result, Ok(true)) {
            eprintln!("{}", tr("A sessão do Windows recusou o comando de mídia."));
        }
    })
}

struct ManagerWatch(Manager, i64, Option<i64>);

impl Drop for ManagerWatch {
    fn drop(&mut self) {
        let _ = self.0.RemoveSessionsChanged(self.1);
        if let Some(token) = self.2 {
            let _ = self.0.RemoveCurrentSessionChanged(token);
        }
    }
}

fn observe(
    tx: mpsc::Sender<Signal>,
    rx: mpsc::Receiver<Signal>,
    publish: impl Fn(Update),
) -> Result<()> {
    let _apartment = Apartment::new()?;
    let manager = wait(Manager::RequestAsync()?)?;
    let sessions_tx = tx.clone();
    let token = manager.SessionsChanged(&TypedEventHandler::new(move |_, _| {
        let _ = sessions_tx.send(Signal::Refresh);
        Ok(())
    }))?;
    let current_tx = tx.clone();
    let current_token = manager
        .CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            let _ = current_tx.send(Signal::Refresh);
            Ok(())
        }))
        .ok();
    let _watch = ManagerWatch(manager.clone(), token, current_token);
    let mut known = Vec::<Subscription>::new();
    let mut serial = 0;
    let mut current = Music::default();
    let mut applied_revision = 0;
    let mut ready = Some(Instant::now());
    loop {
        let signal = match ready {
            Some(at) if Instant::now() >= at => Err(mpsc::RecvTimeoutError::Timeout),
            Some(at) => rx.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected),
        };
        match signal {
            Ok(Signal::Exit) | Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            Ok(Signal::Refresh) => {
                ready.get_or_insert_with(|| Instant::now() + DEBOUNCE);
            }
            Ok(Signal::Seek(track, fraction)) => {
                if current.same_track(&track) && current.seek {
                    if let Some(sub) = known.iter().find(|s| {
                        s.id == track.session && s.revision.load(SeqCst) == applied_revision
                    }) {
                        if sessions(&manager).is_ok_and(|items| items.contains(&sub.session)) {
                            let _ = seek(&sub.session, fraction);
                            ready = Some(Instant::now() + DEBOUNCE);
                        }
                    }
                }
            }
            Ok(Signal::Action(action, id)) => {
                if current.session == id {
                    if let Some(sub) = known.iter().find(|sub| sub.id == id) {
                        if sessions(&manager).is_ok_and(|items| items.contains(&sub.session)) {
                            let _ = dispatch(&sub.session, action);
                        }
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                ready = None;
                let Ok(items) = sessions(&manager) else {
                    continue;
                };
                known.retain(|sub| items.contains(&sub.session));
                for session in items {
                    if !known.iter().any(|sub| sub.session == session) {
                        serial += 1;
                        known.push(Subscription::new(session, serial, &tx));
                    }
                }
                let system_current = manager.GetCurrentSession().ok();
                let selected = known
                    .iter()
                    .max_by_key(|sub| {
                        (
                            session_rank(
                                is_playing(&sub.session),
                                sub.spotify,
                                system_current.as_ref() == Some(&sub.session),
                                current.session == sub.id,
                            ),
                            Reverse(sub.source.as_str()),
                            Reverse(sub.id),
                        )
                    })
                    .map(|sub| sub.id);
                for sub in &mut known {
                    sub.timeline(&tx, Some(sub.id) == selected);
                }
                let Some(sub) = known.iter().find(|sub| Some(sub.id) == selected) else {
                    if current.session != 0 {
                        current = Music::default();
                        publish(Update::State(current.clone()));
                    } else {
                        publish(Update::State(Music::default()));
                    }
                    continue;
                };
                if current.session != sub.id {
                    current = Music::default();
                    applied_revision = 0;
                }
                let stamp = sub.revision.load(SeqCst);
                let mut next = current.clone();
                next.session = sub.id;
                if next.source.is_empty() {
                    next.source.clone_from(&sub.source);
                }
                next.competing_source = known.iter().any(|other| {
                    other.id != sub.id && other.source.eq_ignore_ascii_case(&sub.source)
                });
                let mut properties = None;
                if applied_revision != stamp {
                    properties = sub.session.TryGetMediaPropertiesAsync().and_then(wait).ok();
                    if let Some(p) = &properties {
                        next.title = p.Title().map(|s| s.to_string_lossy()).unwrap_or_default();
                        next.artist = p.Artist().map(|s| s.to_string_lossy()).unwrap_or_default();
                        next.album = p
                            .AlbumTitle()
                            .map(|s| s.to_string_lossy())
                            .unwrap_or_default();
                        applied_revision = stamp;
                    } else {
                        next.title.clear();
                        next.artist.clear();
                        next.album.clear();
                    }
                    if !next.same_track(&current) {
                        next.cover = None;
                    }
                }
                playback(&sub.session, &mut next);
                next.progress = timeline(&sub.session, next.playing);
                if sub.revision.load(SeqCst) != stamp {
                    applied_revision = 0;
                    ready = Some(Instant::now() + DEBOUNCE);
                    continue;
                }
                current = next;
                publish(Update::State(current.clone()));
                if current.cover.is_none() {
                    if let Some(picture) = properties.as_ref().and_then(|p| cover(p).ok()) {
                        if sub.revision.load(SeqCst) == stamp {
                            current.cover = Some(Arc::new(picture));
                            publish(Update::Cover(current.clone()));
                        }
                    }
                }
            }
        }
    }
}

pub struct Media {
    tx: mpsc::Sender<Signal>,
    pub updates: mpsc::Receiver<Update>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Media {
    pub fn new(hwnd: HWND) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let (updates_tx, updates) = mpsc::channel();
        let worker_tx = tx.clone();
        let hwnd = hwnd.0 as usize;
        let thread = std::thread::Builder::new()
            .name("ilha-midia".into())
            .spawn(move || {
                let result = observe(worker_tx, rx, |music| {
                    if updates_tx.send(music).is_ok() {
                        let _ = unsafe {
                            PostMessageW(
                                Some(HWND(hwnd as *mut _)),
                                MUSIC_CHANGED,
                                WPARAM(0),
                                LPARAM(0),
                            )
                        };
                    }
                });
                if let Err(error) = result {
                    eprintln!("Sessão de mídia: {error}");
                }
            })?;
        Ok(Self {
            tx,
            updates,
            thread: Some(thread),
        })
    }

    pub fn seek(&self, track: &Music, fraction: f32) {
        let _ = self.tx.send(Signal::Seek(track.clone(), fraction));
    }

    pub fn action(&self, action: Action, id: u64) {
        let _ = self.tx.send(Signal::Action(action, id));
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        let _ = self.tx.send(Signal::Exit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{is_spotify, session_rank};

    #[test]
    fn seek_respects_offset_duration_and_invalid_timelines() {
        assert_eq!(super::seek_ticks(500, 1500, 0.5), Some(1000));
        assert_eq!(super::seek_ticks(500, 1500, 1.0), Some(1500));
        assert_eq!(super::seek_ticks(500, 500, 0.2), None);
        assert_eq!(super::seek_ticks(500, 1500, f32::NAN), None);
    }
    #[test]
    fn recognizes_spotify_ids_without_misidentifying_browser_media() {
        assert!(is_spotify("Spotify.exe"));
        assert!(is_spotify(r"C:\Program Files\Spotify\Spotify.exe"));
        assert!(is_spotify("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"));
        assert!(!is_spotify("Brave"));
        assert!(!is_spotify("NotSpotify.exe"));
    }
    #[test]
    fn prioritizes_playing_spotify_then_playing_system_session() {
        assert!(session_rank(true, true, false, false) > session_rank(true, false, true, true));
        assert!(session_rank(true, false, false, false) > session_rank(false, true, true, true));
        assert!(session_rank(true, false, true, false) > session_rank(true, false, false, true));
        assert!(session_rank(true, false, false, true) > session_rank(true, false, false, false));
    }
}
