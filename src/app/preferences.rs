use super::*;
use crate::i18n::tr;
use crate::navigation::{Layout, Mode};

impl App {
    pub(super) fn integration_rows(&self) -> Vec<Row> {
        let now = Instant::now();
        let snapshot = &self.metrics.snapshot;
        let codex = if !self.codex_installed {
            tr("Não detectado · como obter")
        } else if !self.settings.extras.codex {
            tr("Atividade desativada")
        } else if self.codex.panel.received {
            tr("Sinal recebido nesta sessão")
        } else if self.codex.panel.connector.is_some() {
            self.codex.panel.status()
        } else {
            tr("Detectado · configurar atividade")
        };
        let spotify = crate::media::is_spotify(&self.music.source);
        let fps = if snapshot.fps.value(now).is_some() {
            tr("Leitura disponível")
        } else if self.shell && !self.visual_fixture && crate::performance::bundled_fps() {
            tr("Instalado · requer sessão")
        } else {
            tr("Sem leitura · requisitos")
        };
        vec![
            Row::new(Target::Choice(410), "Codex", codex),
            Row::new(Target::Choice(411), "FPS · PresentMon", fps),
            Row::new(
                Target::Choice(412),
                tr("Temperatura da CPU"),
                if snapshot.temperatures_at(now)[0].is_some() {
                    tr("Leitura disponível")
                } else {
                    tr("Sem leitura · usar Core Temp")
                },
            ),
            Row::new(
                Target::Choice(413),
                "Downloads",
                if self.settings.extras.downloads {
                    tr("Brave, Chrome ou Edge")
                } else {
                    tr("Indicador desativado")
                },
            ),
            Row::new(
                Target::Choice(414),
                tr("Spotify e mídia"),
                if spotify {
                    tr("Sessão do Spotify selecionada")
                } else if !self.music.source.is_empty() {
                    tr("Outra sessão de mídia ativa")
                } else {
                    tr("Sem sessão · como conectar")
                },
            ),
        ]
    }

    pub(super) fn open_guide(&mut self, command: u32) -> Result<()> {
        let page = match command {
            410 => "codex.html",
            411 => "fps.html",
            412 => "cpu.html",
            413 => "downloads.html",
            414 => "media.html",
            _ => return Err(Error::from(E_INVALIDARG)),
        };
        let file = std::env::current_exe()?
            .with_file_name("integracoes")
            .join(page);
        if self.request.is_none() {
            self.request = Some(release::Request::Guide(file));
        }
        Ok(())
    }

    pub(super) fn layout(&self) -> Layout {
        Layout::new(
            self.settings.extras.order,
            self.settings.modes,
            self.codex_installed,
        )
    }

    pub(super) fn follow_tab(&mut self, busy: bool) {
        let layout = self.layout();
        self.tab
            .follow(self.music.playing && layout.contains(Tab::Music), busy);
        self.tab.current = layout.fallback(self.tab.current);
    }

    pub(super) unsafe fn apply_visibility(&mut self) {
        let layout = self.layout();
        self.tab.current = layout.fallback(self.tab.current);
        self.settle_tabs();
        self.set_hover(None);
        self.dirty();
    }

    pub(super) unsafe fn detect_codex(&mut self) {
        // Change the geometry only while closed. A package install must never move a click.
        if !self.shell
            || self.visual_fixture
            || self.target == View::Panel
            || self.animation.is_some()
            || self.last_detection.elapsed() < Duration::from_secs(60)
        {
            return;
        }
        self.last_detection = Instant::now();
        self.presence_changed(crate::codex::installed());
    }

    pub(super) unsafe fn presence_changed(&mut self, installed: bool) {
        if installed != self.codex_installed {
            self.codex_installed = installed;
            // Drop pending replies with the old installation, even for a forced-visible tab.
            self.codex = Default::default();
            self.codex.panel.absent = !installed;
            self.activities.clear_codex();
            self.clear_codex_reaction();
            self.apply_visibility();
            self.refresh_badge();
        }
    }

    pub(super) fn visibility_rows(&self) -> Vec<Row> {
        Tab::ALL
            .into_iter()
            .map(|tab| {
                let mode = self.settings.modes.0[tab.index()];
                let detail = if mode == Mode::Auto && tab == Tab::Codex && !self.codex_installed {
                    tr("Auto · não detectado")
                } else if mode == Mode::Hide && self.layout().contains(tab) {
                    tr("Visível · última aba")
                } else {
                    mode.label()
                };
                Row::new(
                    Target::Choice(400 + tab.index() as u32),
                    tab.label(),
                    detail,
                )
            })
            .collect()
    }

    pub(super) unsafe fn cycle_tab(&mut self, index: usize) -> Result<()> {
        let previous = self.settings.modes;
        let choice = &mut self.settings.modes.0[index];
        *choice = choice.next();
        if self.shell {
            if let Err(err) = self.settings.save() {
                self.settings.modes = previous;
                return Err(err);
            }
        }
        self.apply_visibility();
        Ok(())
    }
}
