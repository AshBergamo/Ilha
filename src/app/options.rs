//! Preferences shared by the UI, sampling worker and local support summary.
use super::*;
use crate::i18n::tr;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Profile {
    #[default]
    Auto,
    Eco,
    Balanced,
    Visual,
}

impl Profile {
    pub fn resolve(self, unplugged: bool, game: bool, multiple: bool) -> Self {
        match self {
            Self::Auto if unplugged || game || multiple => Self::Eco,
            Self::Auto => Self::Balanced,
            other => other,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => tr("Automático"),
            Self::Eco => tr("Econômico"),
            Self::Balanced => tr("Equilibrado"),
            Self::Visual => tr("Fluidez visual"),
        }
    }
    fn next(self) -> Self {
        match self {
            Self::Auto => Self::Eco,
            Self::Eco => Self::Balanced,
            Self::Balanced => Self::Visual,
            Self::Visual => Self::Auto,
        }
    }
    fn animation(self) -> u32 {
        match self {
            Self::Eco => 30,
            _ => USER_TIMER_MINIMUM,
        }
    }
    fn meter(self) -> u32 {
        match self {
            Self::Eco => 60,
            Self::Visual => 15,
            _ => 30,
        }
    }
}

fn on_battery() -> bool {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status).is_ok() && status.ACLineStatus == 0 }
}

impl App {
    pub(super) fn animation_step(&self) -> u32 {
        // Keep brief panel interactions smooth without accelerating background sampling.
        if self.settings.profile == Profile::Auto
            && !self.on_battery
            && (self.target == View::Panel || self.state.view() == View::Panel)
        {
            Profile::Balanced.animation()
        } else {
            self.pace.animation()
        }
    }
    pub(super) fn meter_step(&self) -> u32 {
        self.pace.meter()
    }
    pub(super) fn refresh_profile(&mut self) {
        let pace = self.settings.profile.resolve(
            self.on_battery,
            self.state.fullscreen || self.game.as_ref().is_some_and(Game::active),
            self.multiple,
        );
        if self.pace != pace {
            self.pace = pace;
            unsafe {
                if self.playback_bars_timer {
                    self.set_playback_bars_timer(false);
                }
                if self.badge_timer {
                    let _ = KillTimer(Some(self.hwnd), TIMER_BADGE);
                    self.badge_timer = false;
                }
                self.dirty();
            }
        }
    }
    pub(super) fn power_changed(&mut self) {
        if !self.shell || self.visual_fixture {
            return;
        }
        self.on_battery = on_battery();
        self.multiple = unsafe { GetSystemMetrics(SM_CMONITORS) > 1 };
        self.watch_metrics();
    }

    pub(super) fn options_rows(&self) -> Vec<Row> {
        vec![
            Row::new(
                Target::Page(Action::Activities),
                tr("Atividades"),
                tr("Início, avisos e indicadores"),
            ),
            Row::new(
                Target::Choice(420),
                tr("Uso de recursos"),
                self.settings.profile.label(),
            ),
            Row::new(
                Target::Choice(421),
                tr("Idioma"),
                self.settings.language.label(),
            ),
            Row::new(
                Target::Choice(422),
                tr("Exibição"),
                self.screens.label(self.settings.display),
            ),
            Row::new(
                Target::Choice(423),
                tr("Tela dos avisos"),
                self.settings.destination.label(),
            ),
            Row::new(
                Target::Page(Action::Updates),
                tr("Atualizações"),
                self.update_label(),
            ),
            Row::new(
                Target::Page(Action::Support),
                tr("Diagnóstico"),
                tr("Revisar dados locais"),
            ),
        ]
    }

    pub(super) unsafe fn change_option(&mut self, command: u32) -> Result<()> {
        let old = self.settings.clone();
        match command {
            420 => self.settings.profile = self.settings.profile.next(),
            421 => self.settings.language = self.settings.language.next(),
            422 => self.settings.display = self.screens.next(self.settings.display),
            423 => self.settings.destination = self.settings.destination.next(),
            430 => self.settings.channel = self.settings.channel.next(),
            _ => return Err(Error::from(E_INVALIDARG)),
        }
        if self.shell && !self.visual_fixture {
            if let Err(err) = self.settings.save() {
                self.settings = old;
                return Err(err);
            }
        }
        if command == 430 {
            self.updates = Default::default();
            self.poll_update()?;
        }
        if command == 421 {
            self.settings.language.activate();
            self.tray.szTip.fill(0);
            for (slot, unit) in self
                .tray
                .szTip
                .iter_mut()
                .zip(tr("Obsidiana • clique direito para opções").encode_utf16())
            {
                *slot = unit;
            }
            if self.shell && !self.visual_fixture {
                let _ = Shell_NotifyIconW(NIM_MODIFY, &self.tray);
            }
            self.renderer = Renderer::for_monitor(self.dpi, self.fit)?;
        }
        if command == 422 {
            self.set_home(true)?;
            self.state.fullscreen = foreground_fullscreen(self.monitor);
            self.sync_listener();
        }
        self.watch_metrics();
        self.dirty();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Profile::*;
    #[test]
    fn automatic_budgets_and_manual_override() {
        assert_eq!(Auto.resolve(false, false, false), Balanced);
        for (b, g, m) in [
            (true, false, false),
            (false, true, false),
            (false, false, true),
        ] {
            assert_eq!(Auto.resolve(b, g, m), Eco);
            assert_eq!(Visual.resolve(b, g, m), Visual);
        }
        assert!(Eco.animation() > Balanced.animation());
        assert!(Eco.meter() > Balanced.meter() && Balanced.meter() > Visual.meter());
        assert_eq!(Auto.next().next().next().next(), Auto);
    }
}
