//! No user strings, paths, IDs, logs or live samples may enter an issue URL.
use super::*;
use crate::updates::{Channel, Status, VERSION};
use std::fmt::Write;

fn support_data(dpi: u32, count: usize, profile: options::Profile) -> [(&'static str, String); 4] {
    [
        (tr("Versão"), format!("Obsidiana {VERSION}")),
        (tr("Plataforma"), "Windows x64".to_owned()),
        (
            tr("Telas · escala"),
            format!("{} · {}%", count, (dpi * 100 + 48) / 96),
        ),
        (tr("Perfil em uso"), profile.label().to_owned()),
    ]
}

fn issue_url(data: &[(&str, String); 4]) -> String {
    let mut url = "https://github.com/AshBergamo/Ilha/issues/new?body=".to_string();
    for (label, value) in data {
        for byte in format!("{label} - {value}\n").bytes() {
            write!(&mut url, "%{byte:02X}").unwrap();
        }
    }
    url
}

impl App {
    pub(super) fn support_rows(&self) -> Vec<Row> {
        let mut rows: Vec<_> = self
            .report_data()
            .into_iter()
            .map(|(l, v)| Row::new(Target::Info, l, v))
            .collect();
        rows.push(Row::new(
            Target::Choice(434),
            tr("Revisar no GitHub"),
            tr("Só o rascunho · pode ser público"),
        ));
        rows
    }
    fn report_data(&self) -> [(&'static str, String); 4] {
        support_data(self.dpi, self.screens.count(), self.pace)
    }
    pub(super) fn channel_label(&self) -> &'static str {
        match self.settings.channel {
            Channel::Stable => tr("Estável"),
            Channel::Beta => "Beta",
            Channel::Off => tr("Desativado"),
        }
    }
    pub(super) fn update_label(&self) -> &'static str {
        match &self.updates.status {
            Status::Idle => self.channel_label(),
            Status::Checking => tr("Consultando…"),
            Status::Unavailable => tr("GitHub indisponível"),
            Status::Inaccessible => tr("Canal inacessível"),
            Status::NoRelease => tr("Sem versão neste canal"),
            Status::Current => tr("Em dia neste canal"),
            Status::Found(_) | Status::Manual(_) => tr("Nova versão"),
            Status::Blocked(_) => tr("Não verificado"),
            Status::Downloading => tr("Baixando e verificando…"),
            Status::Ready(_) => tr("Pronto para instalar"),
        }
    }

    pub(super) fn update_rows(&self) -> Vec<Row> {
        let busy = matches!(self.updates.status, Status::Checking | Status::Downloading);
        let mut rows = vec![
            Row::new(Target::Info, tr("Em uso"), VERSION),
            Row::new(
                if self.settings.read_only {
                    Target::Info
                } else {
                    Target::Choice(430)
                },
                tr("Canal automático"),
                self.channel_label(),
            ),
            Row::new(
                if busy
                    || self.settings.read_only
                    || self.settings.channel == Channel::Off
                    || matches!(self.updates.status, Status::Ready(_))
                {
                    Target::Info
                } else {
                    Target::Choice(431)
                },
                tr("Consultar agora"),
                if self.settings.read_only {
                    tr("Preferências protegidas")
                } else if matches!(self.updates.status, Status::Idle)
                    && self.settings.channel != Channel::Off
                {
                    tr("Ainda sem consulta")
                } else {
                    self.update_label()
                },
            ),
        ];
        match &self.updates.status {
            Status::Found(o) => rows.push(Row::new(
                Target::Choice(432),
                tr("Baixar e verificar"),
                o.version.clone(),
            )),
            Status::Ready(v) => rows.push(Row::new(
                Target::Choice(432),
                tr("Encerrar e instalar"),
                v.version.clone(),
            )),
            Status::Manual(version) => rows.push(Row::new(
                Target::Info,
                tr("Atualização manual"),
                version.clone(),
            )),
            Status::Blocked(_) => rows.push(Row::new(
                Target::Info,
                tr("Instalação bloqueada"),
                tr("Assinatura ou dados inválidos"),
            )),
            _ => {}
        }
        let (label, detail) = if matches!(self.updates.status, Status::Manual(_)) {
            (
                tr("Ver versão no GitHub"),
                tr("Cópia portátil ou não verificada"),
            )
        } else {
            (tr("Ver versões"), "GitHub Releases")
        };
        rows.push(Row::new(Target::Choice(433), label, detail));
        rows
    }

    pub(super) unsafe fn update_action(&mut self, id: u32) -> Result<()> {
        if !self.shell || self.visual_fixture || self.request.is_some() {
            return Ok(());
        }
        self.request = match id {
            431 => {
                if !self.settings.read_only {
                    self.updates.refresh(self.hwnd, self.settings.channel, true);
                }
                None
            }
            432 => match &self.updates.status {
                Status::Found(o) => Some(Request::Download(self.settings.channel, o.clone())),
                Status::Ready(v) => {
                    Some(Request::Install(self.settings.channel, v.version.clone()))
                }
                _ => None,
            },
            433 => Some(Request::Open(match &self.updates.status {
                Status::Blocked(o) | Status::Found(o) => crate::updates::release_page(&o.version),
                Status::Manual(v) => crate::updates::release_page(v),
                _ => "https://github.com/AshBergamo/Ilha/releases".into(),
            })),
            434 => Some(Request::Support(self.report_data())),
            _ => return Err(Error::from(E_INVALIDARG)),
        };
        Ok(())
    }
    pub(super) unsafe fn poll_update(&mut self) -> Result<()> {
        if !self.shell || self.visual_fixture || self.settings.read_only {
            return Ok(());
        }
        let received = self.updates.take();
        let checking = matches!(self.updates.status, Status::Checking);
        self.updates
            .refresh(self.hwnd, self.settings.channel, false);
        if (received || (!checking && matches!(self.updates.status, Status::Checking)))
            && self
                .submenu
                .as_ref()
                .is_some_and(|m| matches!(m.kind, Action::Options | Action::Updates))
        {
            self.rebuild_submenu(false);
        }
        if received {
            if let Some(version) = self.updates.new_announcement() {
                let title = format!("Obsidiana {version}");
                self.enqueue(Alert::local(
                    Local::Update,
                    &title,
                    tr("Ajustes › Preferências › Atualizações"),
                ))?;
            }
        }
        Ok(())
    }
}

pub(super) enum Request {
    Open(String),
    Settings(&'static str),
    Guide(std::path::PathBuf),
    Download(Channel, crate::updates::Offer),
    Install(Channel, String),
    Support([(&'static str, String); 4]),
}
impl Request {
    fn question(&self) -> Option<String> {
        match self {
            Self::Open(_) | Self::Guide(_) | Self::Settings(_) => None,
            Self::Download(_, o) => {
                let prompt = tr("Baixar o instalador e verificar a assinatura? Você decidirá depois se quer instalar.");
                Some(format!("Obsidiana {}\n\n{prompt}", o.version))
            }
            Self::Install(_, version) => {
                let prompt = tr("Abrir o instalador verificado e encerrar a Ilha? Os avisos da sessão serão perdidos.");
                Some(format!("Obsidiana {version}\n\n{prompt}"))
            }
            Self::Support(data) => {
                let mut body = String::new();
                for (key, value) in data {
                    writeln!(&mut body, "{key} - {value}").unwrap();
                }
                body.push('\n');
                body.push_str(tr("Enviar estes dados ao GitHub para abrir um rascunho? Você decide se publica. Uma issue pode ficar pública."));
                Some(body)
            }
        }
    }
}

pub(super) unsafe fn dispatch(hwnd: HWND) -> Result<()> {
    dispatch_with(hwnd, |text| {
        MessageBoxW(
            Some(hwnd),
            &HSTRING::from(text),
            w!("Obsidiana"),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION,
        ) == IDYES
    })
}

// Native dialogs and shell verbs pump messages. Never hold the App borrow over one.
unsafe fn dispatch_with(hwnd: HWND, confirm: impl FnOnce(&str) -> bool) -> Result<()> {
    let Some(request) = APP.with_borrow_mut(|s| s.as_mut()?.request.take()) else {
        return Ok(());
    };
    if request.question().is_some_and(|text| !confirm(&text)) {
        return Ok(());
    }
    if !IsWindow(Some(hwnd)).as_bool() {
        return Ok(());
    }
    let browser_error = tr("Não foi possível abrir o navegador.");
    let (destination, failure) = match request {
        Request::Open(url) => (HSTRING::from(url), browser_error),
        Request::Support(data) => (HSTRING::from(issue_url(&data)), browser_error),
        Request::Settings(uri) => (
            HSTRING::from(uri),
            tr("O Windows não abriu a página de configurações."),
        ),
        Request::Guide(path) => {
            let error = tr("Não foi possível abrir o guia local. Confira a pasta de integrações.");
            if !path.is_file() {
                return Err(Error::new(E_FAIL, error));
            }
            (HSTRING::from(path.as_path()), error)
        }
        task => {
            return APP.with_borrow_mut(|slot| -> Result<()> {
                let Some(app) = slot.as_mut().filter(|app| {
                    app.hwnd == hwnd
                        && app.shell
                        && !app.visual_fixture
                        && !app.settings.read_only
                        && app.settings.channel != Channel::Off
                }) else {
                    return Ok(());
                };
                match (task, &mut app.updates.status) {
                    (Request::Download(channel, expected), Status::Found(current))
                        if app.settings.channel == channel && expected == *current =>
                    {
                        app.updates
                            .download(hwnd, Settings::path().with_file_name("updates"));
                        if app
                            .submenu
                            .as_ref()
                            .is_some_and(|m| m.kind == Action::Updates)
                        {
                            app.rebuild_submenu(false);
                        }
                    }
                    (Request::Install(channel, version), Status::Ready(verified))
                        if app.settings.channel == channel && verified.version == version =>
                    {
                        verified.launch()?;
                        PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))?;
                    }
                    _ => {}
                }
                Ok(())
            })
        }
    };
    if ShellExecuteW(
        Some(hwnd),
        w!("open"),
        &destination,
        PCWSTR::null(),
        PCWSTR::null(),
        SW_SHOWNORMAL,
    )
    .0 as isize
        <= 32
    {
        return Err(Error::new(E_FAIL, failure));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn confirmation_allows_a_nested_close_without_opening_a_browser() -> Result<()> {
        diagnostics::isolated(|| unsafe {
            let hwnd = create_window()?;
            let mut app = App::new(hwnd, false)?;
            app.open_settings(Action::Wifi);
            assert!(app.request.is_none());
            app.open_guide(410)?;
            assert!(
                matches!(app.request.take(), Some(Request::Guide(path)) if path.ends_with("integracoes/codex.html"))
            );
            assert!(app.open_guide(415).is_err());
            app.updates.status = Status::Manual("1.0.1".into());
            let rows = app.update_rows();
            assert_eq!(rows.len(), 5);
            assert!(rows[3].target == Target::Info);
            assert!(rows[4].target == Target::Choice(433));
            assert!(rows.iter().all(|row| row.target != Target::Choice(432)));
            app.updates.status = Status::Idle;
            app.settings.read_only = true;
            assert!(app
                .update_rows()
                .iter()
                .take(3)
                .all(|r| r.target == Target::Info));
            app.request = Some(Request::Support(app.report_data()));
            APP.with_borrow_mut(|slot| *slot = Some(app));
            let mut confirmed = false;
            dispatch_with(hwnd, |question| {
                assert!(question.contains(VERSION));
                assert!(APP.with_borrow(|s| s.as_ref().unwrap().request.is_none()));
                let _ = SendMessageW(hwnd, WM_CLOSE, None, None);
                confirmed = true;
                false
            })?;
            assert!(confirmed && APP.with_borrow(Option::is_none));
            assert!(!IsWindow(Some(hwnd)).as_bool());
            Ok(())
        })
    }

    #[test]
    fn support_preview_and_draft_use_only_the_four_approved_values() {
        let data = support_data(144, 2, options::Profile::Eco);
        assert_eq!(data[2].1, "2 · 150%");
        let url = issue_url(&data);
        assert!(url.starts_with("https://github.com/AshBergamo/Ilha/issues/new?body="));
        let body = url.split_once('=').unwrap().1;
        assert_eq!(body.matches("%0A").count(), 4);
        assert!(body.bytes().all(|b| b.is_ascii_hexdigit() || b == b'%'));
        assert!(!body.contains("%5C"));
    }
}
