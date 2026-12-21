use crate::i18n::tr;
use crate::{
    model::Volume,
    system::{
        endpoint_name, owned_string, wake, Audio, ISLAND_VOLUME, SESSIONS_CHANGED,
        SESSION_LEVEL_CHANGED,
    },
};
use std::{
    cell::OnceCell,
    collections::HashSet,
    sync::{Arc, Mutex},
};
use windows::{
    core::{implement, w, Interface, HSTRING, PCWSTR, PWSTR},
    Win32::{
        Foundation::{CloseHandle, ERROR_SUCCESS, HWND, S_OK},
        Media::Audio::{Endpoints::IAudioMeterInformation, *},
        Storage::{
            FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
            Packaging::Appx::GetApplicationUserModelId,
        },
        System::{
            Com::CLSCTX_INPROC_SERVER,
            Threading::{
                OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
        UI::{
            Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON},
            WindowsAndMessaging::{DestroyIcon, HICON},
        },
    },
};
use windows_core::{AgileReference, BOOL, GUID};

type NewSessions = Arc<Mutex<Vec<AgileReference<IAudioSessionControl>>>>;

#[implement(IAudioSessionNotification, IAudioSessionEvents)]
struct Events {
    hwnd: usize,
    created: Option<NewSessions>,
}

impl IAudioSessionNotification_Impl for Events_Impl {
    fn OnSessionCreated(
        &self,
        session: windows_core::Ref<IAudioSessionControl>,
    ) -> windows::core::Result<()> {
        if let (Some(created), Some(session)) = (&self.created, session.as_ref()) {
            if let Ok(reference) = AgileReference::new(session) {
                created.lock().unwrap().push(reference);
            }
        }
        wake(self.hwnd, SESSIONS_CHANGED);
        Ok(())
    }
}

impl IAudioSessionEvents_Impl for Events_Impl {
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> windows::core::Result<()> {
        wake(self.hwnd, SESSIONS_CHANGED);
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> windows::core::Result<()> {
        wake(self.hwnd, SESSION_LEVEL_CHANGED);
        Ok(())
    }
    fn OnChannelVolumeChanged(
        &self,
        _: u32,
        _: *const f32,
        _: u32,
        _: *const GUID,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnStateChanged(&self, _: AudioSessionState) -> windows::core::Result<()> {
        wake(self.hwnd, SESSIONS_CHANGED);
        Ok(())
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> windows::core::Result<()> {
        wake(self.hwnd, SESSIONS_CHANGED);
        Ok(())
    }
}

#[derive(Default)]
struct Identity {
    app_id: String,
    executable: String,
    #[cfg(feature = "prova-sessoes")]
    pid: u32,
}

fn basename(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

impl Identity {
    fn matches(&self, source: &str) -> bool {
        if source.is_empty() {
            return false;
        }
        if !self.app_id.is_empty() && source.eq_ignore_ascii_case(&self.app_id) {
            return true;
        }
        if self.executable.is_empty() {
            return false;
        }
        if source.contains(['\\', '/']) {
            return source
                .replace('/', "\\")
                .eq_ignore_ascii_case(&self.executable);
        }
        let executable = basename(&self.executable);
        // Chromium and classic Spotify can publish an explicit source ID instead of a path.
        executable.eq_ignore_ascii_case(source)
            || [
                ("MSEdge", "msedge.exe"),
                ("Chrome", "chrome.exe"),
                ("Spotify", "spotify.exe"),
            ]
            .iter()
            .any(|(id, image)| {
                source.eq_ignore_ascii_case(id) && executable.eq_ignore_ascii_case(image)
            })
    }
}

unsafe fn process_identity(control: &IAudioSessionControl2) -> Identity {
    let mut pid = 0;
    // AUDCLNT_S_NO_SINGLE_PROCESS carries a PID but does not identify the whole session.
    let status = (Interface::vtable(control).GetProcessId)(Interface::as_raw(control), &mut pid);
    // AUDCLNT_S_NO_SINGLE_PROCESS returns the creator's PID, not the session owner.
    if status != S_OK || pid == 0 {
        return Identity::default();
    }
    let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
        return Identity::default();
    };
    let mut buffer = [0u16; 512];
    let mut length = buffer.len() as u32;
    let app_id =
        if GetApplicationUserModelId(process, &mut length, Some(PWSTR(buffer.as_mut_ptr())))
            == ERROR_SUCCESS
        {
            String::from_utf16_lossy(&buffer[..length.saturating_sub(1) as usize])
        } else {
            String::new()
        };
    length = buffer.len() as u32;
    let executable = if QueryFullProcessImageNameW(
        process,
        PROCESS_NAME_WIN32,
        PWSTR(buffer.as_mut_ptr()),
        &mut length,
    )
    .is_ok()
    {
        String::from_utf16_lossy(&buffer[..length as usize])
    } else {
        String::new()
    };
    let _ = CloseHandle(process);
    Identity {
        app_id,
        executable,
        #[cfg(feature = "prova-sessoes")]
        pid,
    }
}

fn fallback_name(executable: &str) -> &str {
    let image = basename(executable);
    match image.to_ascii_lowercase().as_str() {
        "spotify.exe" => "Spotify",
        "msedge.exe" => "Microsoft Edge",
        "chrome.exe" => "Google Chrome",
        "firefox.exe" => "Mozilla Firefox",
        "explorer.exe" => tr("Explorador de Arquivos"),
        "discord.exe" => "Discord",
        "vlc.exe" => "VLC",
        "" => tr("Sessão do Windows"),
        _ => image.strip_suffix(".exe").unwrap_or(image),
    }
}

unsafe fn file_description(executable: &str) -> Option<String> {
    if executable.is_empty() {
        return None;
    }
    let path = HSTRING::from(executable);
    let size = GetFileVersionInfoSizeW(&path, None);
    if !(1..=1024 * 1024).contains(&size) {
        return None;
    }
    let mut version = vec![0u32; (size as usize).div_ceil(4)];
    let block = version.as_mut_ptr().cast();
    GetFileVersionInfoW(&path, None, size, block).ok()?;
    let mut pointer = std::ptr::null_mut();
    let mut length = 0;
    if !VerQueryValueW(
        block,
        w!(r"\VarFileInfo\Translation"),
        &mut pointer,
        &mut length,
    )
    .as_bool()
        || length < 4
    {
        return None;
    }
    let [lang, page] = pointer.cast::<[u16; 2]>().read_unaligned();
    let key = HSTRING::from(format!(
        r"\StringFileInfo\{lang:04x}{page:04x}\FileDescription"
    ));
    if !VerQueryValueW(block, &key, &mut pointer, &mut length).as_bool()
        || !(2..=512).contains(&length)
    {
        return None;
    }
    let description = String::from_utf16_lossy(std::slice::from_raw_parts(
        pointer.cast(),
        length as usize - 1,
    ));
    (!description.trim().is_empty()).then_some(description)
}

pub struct Session {
    // The device and instance jointly identify the exact control, even after a route change.
    pub id: (String, String),
    pub name: String,
    pub endpoint: Arc<str>,
    pub system_sounds: bool,
    icon: OnceCell<HICON>,
    app_name: OnceCell<String>,
    identity: Identity,
    control: IAudioSessionControl,
    volume: Option<ISimpleAudioVolume>,
    meter: OnceCell<Option<IAudioMeterInformation>>,
    events: Option<IAudioSessionEvents>,
    pub state: Volume,
}

impl Session {
    fn new(
        device: &str,
        endpoint: Arc<str>,
        control: IAudioSessionControl,
        hwnd: usize,
    ) -> Option<Self> {
        let extended: IAudioSessionControl2 = control.cast().ok()?;
        unsafe {
            let id = owned_string(extended.GetSessionInstanceIdentifier().ok()?).ok()?;
            if id.is_empty() || control.GetState().ok() == Some(AudioSessionStateExpired) {
                return None;
            }
            let identity = process_identity(&extended);
            let volume = control.cast().ok();
            let display = control
                .GetDisplayName()
                .ok()
                .and_then(|name| owned_string(name).ok())
                .filter(|name| !name.is_empty() && !name.starts_with('@'));
            let system_sounds = extended.IsSystemSoundsSession() == S_OK;
            let name = if system_sounds {
                tr("Sons do sistema").to_owned()
            } else {
                display
                    .filter(|name| {
                        !name.trim().eq_ignore_ascii_case("Sons do sistema")
                            && !name.trim().eq_ignore_ascii_case("System Sounds")
                    })
                    .unwrap_or_default()
            };
            let listener: IAudioSessionNotification = Events {
                hwnd,
                created: None,
            }
            .into();
            let events: IAudioSessionEvents = listener.cast().ok()?;
            control.RegisterAudioSessionNotification(&events).ok()?;
            let mut result = Self {
                id: (device.into(), id),
                name,
                endpoint,
                system_sounds,
                icon: OnceCell::new(),
                app_name: OnceCell::new(),
                identity,
                control,
                volume,
                meter: OnceCell::new(),
                events: Some(events),
                state: Volume::default(),
            };
            result.read();
            Some(result)
        }
    }

    pub fn friendly_name(&self) -> &str {
        if self.system_sounds {
            return tr("Sons do sistema");
        }
        if !self.name.is_empty() {
            return &self.name;
        }
        self.app_name.get_or_init(|| unsafe {
            file_description(&self.identity.executable)
                .filter(|name| {
                    !name.trim().eq_ignore_ascii_case("Sons do sistema")
                        && !name.trim().eq_ignore_ascii_case("System Sounds")
                })
                .unwrap_or_else(|| fallback_name(&self.identity.executable).into())
        })
    }

    pub fn icon(&self) -> HICON {
        *self.icon.get_or_init(|| {
            let mut info = SHFILEINFOW::default();
            if !self.identity.executable.is_empty() {
                unsafe {
                    SHGetFileInfoW(
                        &HSTRING::from(&self.identity.executable),
                        Default::default(),
                        Some(&mut info),
                        std::mem::size_of::<SHFILEINFOW>() as u32,
                        SHGFI_ICON | SHGFI_SMALLICON,
                    );
                }
            }
            info.hIcon
        })
    }

    fn read(&mut self) {
        self.state = (|| unsafe {
            let control = self.volume.as_ref()?;
            Some(Volume {
                level: control.GetMasterVolume().ok()?.clamp(0.0, 1.0),
                muted: control.GetMute().ok()?.as_bool(),
                available: true,
            })
        })()
        .unwrap_or_default();
    }

    pub fn level(&mut self, value: f32) {
        if let Some(volume) = &self.volume {
            let _ = unsafe { volume.SetMasterVolume(value, &ISLAND_VOLUME) };
            self.read();
        }
    }

    pub fn mute(&mut self) {
        if let Some(volume) = &self.volume {
            let _ = unsafe { volume.SetMute(!self.state.muted, &ISLAND_VOLUME) };
            self.read();
        }
    }

    pub fn peak(&self) -> Option<f32> {
        let meter = self
            .meter
            .get_or_init(|| self.control.cast().ok())
            .as_ref()?;
        if self.state.available && self.state.muted {
            return Some(0.0);
        }
        unsafe { meter.GetPeakValue() }
            .ok()
            .filter(|value| value.is_finite())
    }

    fn live(&self) -> bool {
        unsafe {
            self.control
                .GetState()
                .is_ok_and(|state| state != AudioSessionStateExpired)
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(icon) = self.icon.get().filter(|icon| !icon.is_invalid()) {
            let _ = unsafe { DestroyIcon(*icon) };
        }
        if let Some(events) = &self.events {
            let _ = unsafe { self.control.UnregisterAudioSessionNotification(events) };
        }
    }
}

struct Manager {
    id: String,
    name: Arc<str>,
    audio: IAudioSessionManager2,
    events: IAudioSessionNotification,
    created: NewSessions,
}

impl Drop for Manager {
    fn drop(&mut self) {
        let _ = unsafe { self.audio.UnregisterSessionNotification(&self.events) };
    }
}

#[derive(Default)]
pub struct Sessions {
    managers: Vec<Manager>,
    pub entries: Vec<Session>,
}

impl Sessions {
    pub fn connected(&self) -> bool {
        !self.managers.is_empty()
    }

    pub fn connect(&mut self, audio: &Audio, hwnd: HWND) {
        self.entries.clear();
        self.managers.clear();
        for device in audio.render_devices().unwrap_or_default() {
            unsafe {
                let (Ok(id), Ok(manager)) = (
                    device.GetId().and_then(|id| owned_string(id)),
                    device.Activate::<IAudioSessionManager2>(CLSCTX_INPROC_SERVER, None),
                ) else {
                    continue;
                };
                let created = Arc::new(Mutex::new(Vec::new()));
                let events: IAudioSessionNotification = Events {
                    hwnd: hwnd.0 as usize,
                    created: Some(created.clone()),
                }
                .into();
                if manager.RegisterSessionNotification(&events).is_ok() {
                    self.managers.push(Manager {
                        id,
                        name: endpoint_name(&device)
                            .unwrap_or_else(|_| tr("Saída de áudio").into())
                            .into(),
                        audio: manager,
                        events,
                        created,
                    });
                }
            }
        }
        self.refresh(hwnd);
    }

    pub fn refresh(&mut self, hwnd: HWND) {
        self.entries.retain(Session::live);
        let mut seen: HashSet<_> = self
            .entries
            .iter()
            .map(|session| session.id.clone())
            .collect();
        for manager in &self.managers {
            let mut candidates: Vec<_> = std::mem::take(&mut *manager.created.lock().unwrap())
                .into_iter()
                .filter_map(|reference| reference.resolve().ok())
                .collect();
            if let Ok(entries) = unsafe { manager.audio.GetSessionEnumerator() } {
                let count = unsafe { entries.GetCount() }.unwrap_or(0);
                candidates.extend(
                    (0..count).filter_map(|index| unsafe { entries.GetSession(index).ok() }),
                );
            }
            for control in candidates {
                let existing = (|| unsafe {
                    let extended: IAudioSessionControl2 = control.cast().ok()?;
                    owned_string(extended.GetSessionInstanceIdentifier().ok()?).ok()
                })();
                if existing.is_some_and(|id| seen.contains(&(manager.id.clone(), id))) {
                    continue;
                }
                if let Some(session) =
                    Session::new(&manager.id, manager.name.clone(), control, hwnd.0 as usize)
                {
                    seen.insert(session.id.clone());
                    self.entries.push(session);
                }
            }
        }
    }

    pub fn levels(&mut self) {
        self.entries.iter_mut().for_each(Session::read);
    }

    pub fn for_source(&self, source: &str, competing_same_app: bool) -> Option<usize> {
        if competing_same_app {
            return None;
        }
        unique(
            self.entries
                .iter()
                .enumerate()
                .filter_map(|(index, session)| {
                    (session.identity.matches(source) && session.live()).then_some(index)
                }),
        )
        .filter(|index| self.entries[*index].state.available)
    }

    #[cfg(feature = "prova-sessoes")]
    pub fn test_index(&self, pid: u32) -> Option<usize> {
        unique(self.entries.iter().enumerate().filter_map(|(i, session)| {
            (session.identity.pid == pid && session.state.available).then_some(i)
        }))
    }
}

fn unique<T>(mut matches: impl Iterator<Item = T>) -> Option<T> {
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_requires_evidence_and_rejects_ambiguous_sessions() {
        let edge = Identity {
            executable: r"C:\Apps\msedge.exe".into(),
            app_id: String::new(),
            #[cfg(feature = "prova-sessoes")]
            pid: 1,
        };
        assert!(edge.matches("MSEdge"));
        assert!(edge.matches(r"c:\apps\msedge.exe"));
        assert!(!edge.matches(r"C:\Other\msedge.exe"));
        assert!(!edge.matches("Chrome"));
        assert!(!Identity::default().matches("MSEdge"));
        assert_eq!(unique([3].into_iter()), Some(3));
        assert_eq!(unique([3, 4].into_iter()), None);
    }
}
