//! Observe Core Audio session state only. No stream, samples or process identity.
use super::*;
use std::sync::{Arc, Mutex};
use windows_core::{AgileReference, BOOL};

pub const CHANGED: u32 = 0x8000 + 54;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Indicator {
    InUse,
    Muted,
}

type Pending = Arc<Mutex<Vec<AgileReference<IAudioSessionControl>>>>;

#[implement(IAudioSessionNotification, IAudioSessionEvents)]
struct Events {
    hwnd: usize,
    pending: Pending,
}

impl IAudioSessionNotification_Impl for Events_Impl {
    fn OnSessionCreated(&self, session: windows_core::Ref<IAudioSessionControl>) -> Result<()> {
        // The enumerator can miss a session delivered through this callback.
        if let Some(control) = session.as_ref() {
            let reference = AgileReference::new(control)?;
            self.pending.lock().unwrap().push(reference);
            wake(self.hwnd, CHANGED);
        }
        Ok(())
    }
}

impl IAudioSessionEvents_Impl for Events_Impl {
    fn OnStateChanged(&self, _: AudioSessionState) -> Result<()> {
        wake(self.hwnd, CHANGED);
        Ok(())
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> {
        wake(self.hwnd, CHANGED);
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> Result<()> {
        wake(self.hwnd, CHANGED);
        Ok(())
    }
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> {
        Ok(())
    }
}

struct Input {
    default: bool,
    manager: IAudioSessionManager2,
    events: IAudioSessionNotification,
    changes: IAudioSessionEvents,
    pending: Pending,
    sessions: BTreeMap<String, IAudioSessionControl>,
}

impl Input {
    unsafe fn new(device: IMMDevice, default_id: &str, hwnd: HWND) -> Result<Self> {
        let default = owned_string(device.GetId()?)? == default_id;
        let manager = device.Activate::<IAudioSessionManager2>(CLSCTX_INPROC_SERVER, None)?;
        let pending = Pending::default();
        let events: IAudioSessionNotification = Events {
            hwnd: hwnd.0 as usize,
            pending: pending.clone(),
        }
        .into();
        let changes = events.cast()?;
        manager.RegisterSessionNotification(&events)?;
        let mut input = Self {
            default,
            manager,
            events,
            changes,
            pending,
            sessions: BTreeMap::new(),
        };
        // GetCount must follow registration for session notifications to start.
        let list = input.manager.GetSessionEnumerator()?;
        for i in 0..list.GetCount()? {
            if let Ok(control) = list.GetSession(i) {
                input.subscribe(control);
            }
        }
        Ok(input)
    }

    unsafe fn subscribe(&mut self, control: IAudioSessionControl) {
        let Ok(id) = control
            .cast::<IAudioSessionControl2>()
            .and_then(|s| s.GetSessionInstanceIdentifier())
            .and_then(|s| owned_string(s))
        else {
            return;
        };
        if !id.is_empty()
            && !self.sessions.contains_key(&id)
            && control
                .RegisterAudioSessionNotification(&self.changes)
                .is_ok()
        {
            self.sessions.insert(id, control);
        }
    }

    unsafe fn refresh(&mut self, state: &mut Activity) {
        let pending = std::mem::take(&mut *self.pending.lock().unwrap());
        for reference in pending {
            if let Ok(control) = reference.resolve() {
                self.subscribe(control);
            }
        }
        self.sessions.retain(|_, control| {
            match control.GetState() {
                Ok(s) if s == AudioSessionStateActive => {
                    if self.default {
                        state.primary = true;
                    } else if control
                        .cast::<ISimpleAudioVolume>()
                        .and_then(|v| v.GetMute())
                        .is_ok_and(|v| v.as_bool())
                    {
                        state.other_muted = true;
                    } else {
                        state.other_active = true;
                    }
                }
                Ok(s) if s == AudioSessionStateInactive => {}
                _ => {
                    let _ = control.UnregisterAudioSessionNotification(&self.changes);
                    return false;
                }
            }
            true
        });
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        unsafe {
            let _ = self.manager.UnregisterSessionNotification(&self.events);
            for control in self.sessions.values() {
                let _ = control.UnregisterAudioSessionNotification(&self.changes);
            }
        }
    }
}

#[derive(Default, PartialEq, Eq)]
struct Activity {
    primary: bool,
    other_active: bool,
    other_muted: bool,
}

#[derive(Default)]
pub struct Watch {
    inputs: Vec<Input>,
    active: Activity,
}

impl Watch {
    pub fn connect(&mut self, audio: &Audio, hwnd: HWND) {
        self.inputs.clear();
        unsafe {
            if let Ok(list) = audio
                .enumerator
                .EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)
            {
                for i in 0..list.GetCount().unwrap_or_default() {
                    if let Ok(input) = list
                        .Item(i)
                        .and_then(|d| Input::new(d, &audio.input.id, hwnd))
                    {
                        self.inputs.push(input);
                    }
                }
            }
        }
        self.refresh();
    }

    pub fn refresh(&mut self) -> bool {
        let mut next = Activity::default();
        for input in &mut self.inputs {
            unsafe { input.refresh(&mut next) }
        }
        let changed = self.active != next;
        self.active = next;
        changed
    }

    pub fn indicator(&self, mic: Volume) -> Option<Indicator> {
        let muted = mic.available && mic.muted;
        if self.active.other_active || (self.active.primary && !muted) {
            Some(Indicator::InUse)
        } else if muted || self.active.other_muted {
            Some(Indicator::Muted)
        } else {
            None
        }
    }
}

pub fn probe(hwnd: HWND) -> Result<()> {
    let audio = Audio::new(hwnd)?;
    let count = unsafe {
        audio
            .enumerator
            .EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?
            .GetCount()?
    };
    let mut watch = Watch::default();
    watch.connect(&audio, hwnd);
    if count == 0 || count as usize != watch.inputs.len() {
        return Err(Error::new(
            E_FAIL,
            "Sem entrada ativa ou inscrição incompleta de microfone.",
        ));
    }
    watch.refresh();
    let sessions: usize = watch.inputs.iter().map(|i| i.sessions.len()).sum();
    println!("Core Audio · {count} entradas monitoradas · {sessions} sessões · sem abrir fluxo de áudio.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_input_takes_priority_over_a_muted_default() {
        let mut watch = Watch::default();
        let mut mic = Volume {
            muted: true,
            ..Default::default()
        };
        assert_eq!(watch.indicator(mic), None);
        mic.available = true;
        assert_eq!(watch.indicator(mic), Some(Indicator::Muted));
        watch.active.other_active = true;
        assert_eq!(watch.indicator(mic), Some(Indicator::InUse));
        watch.active.other_active = false;
        watch.active.primary = true;
        assert_eq!(watch.indicator(mic), Some(Indicator::Muted));
        mic.muted = false;
        watch.active.other_muted = true;
        assert_eq!(watch.indicator(mic), Some(Indicator::InUse));
        watch.active.primary = false;
        assert_eq!(watch.indicator(mic), Some(Indicator::Muted));
        watch.active = Activity::default();
        assert_eq!(watch.indicator(mic), None);
    }
}
