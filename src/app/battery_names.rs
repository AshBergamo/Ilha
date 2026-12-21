use super::*;
use crate::i18n::tr;
use crate::system::peripherals::Battery;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use windows::Win32::UI::Controls::{EM_SETLIMITTEXT, EM_SETSEL};

pub(super) const FINISH: u32 = WM_APP + 59;
const LIMIT: usize = 36;

#[derive(Default)]
pub(super) struct Aliases {
    names: BTreeMap<u64, String>,
    read_only: bool,
}

fn valid(name: &str) -> bool {
    name.encode_utf16().count() <= LIMIT
        && !name.chars().any(|c| {
            c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

impl Aliases {
    fn path() -> PathBuf {
        Settings::path().with_file_name("perifericos-v1.txt")
    }

    fn read(path: &Path) -> std::io::Result<Self> {
        use std::io::{ErrorKind, Read};
        let file = match std::fs::File::open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        let mut text = String::new();
        file.take(Settings::MAX_BYTES + 1)
            .read_to_string(&mut text)?;
        if text.len() as u64 > Settings::MAX_BYTES {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut names = BTreeMap::new();
        for line in text.lines() {
            let (key, value) = line.split_once('=').ok_or(ErrorKind::InvalidData)?;
            let id = u64::from_str_radix(key, 16).map_err(|_| ErrorKind::InvalidData)?;
            if key.len() != 16
                || value.trim().is_empty()
                || !valid(value)
                || names.insert(id, value.into()).is_some()
            {
                return Err(ErrorKind::InvalidData.into());
            }
        }
        Ok(Self {
            names,
            read_only: false,
        })
    }

    pub(super) fn load() -> Self {
        report(tr("Apelidos"), Self::read(&Self::path())).unwrap_or_else(|| Self {
            read_only: true,
            ..Default::default()
        })
    }

    pub(super) fn save(&mut self, id: u64, name: &str, path: Option<&Path>) -> Result<()> {
        use std::fmt::Write;
        if self.read_only || !valid(name) {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        let mut next = self.names.clone();
        if name.trim().is_empty() {
            next.remove(&id);
        } else {
            next.insert(id, name.trim().into());
        }
        if let Some(file) = path {
            let mut text = String::new();
            for (key, value) in &next {
                let _ = writeln!(text, "{key:016x}={value}");
            }
            Settings::write_file(file, &text)?;
        }
        self.names = next;
        Ok(())
    }

    pub(super) fn display<'a>(&'a self, id: u64, original: &'a str) -> &'a str {
        self.names.get(&id).map_or(original, String::as_str)
    }

    fn label<'a>(&'a self, b: &'a Battery) -> &'a str {
        self.display(b.id, &b.name)
    }

    pub(super) fn rows(&self, levels: &[Battery]) -> Vec<Row> {
        if levels.is_empty() {
            return vec![Row::new(
                Target::Info,
                tr("Sem baterias disponíveis"),
                tr("A lista será atualizada ao conectar um periférico"),
            )];
        }
        levels
            .iter()
            .map(|b| {
                let mut detail = b.percent.map_or_else(
                    || tr("Sem nível informado").to_string(),
                    |n| tr_format!("{n}% de bateria", n = n),
                );
                if self.names.contains_key(&b.id) {
                    detail.push_str("   ·   ");
                    detail.push_str(&b.name);
                }
                let mut row = Row::new(Target::Battery(b.id, b.kind), self.label(b), detail);
                row.battery = b.percent;
                row
            })
            .collect()
    }

    pub(super) fn summary(&self, levels: &[Battery]) -> String {
        let mut label = String::from(tr("Baterias"));
        for b in levels.iter().take(2) {
            label.push_str(&format!(
                ", {} {}",
                self.label(b),
                b.percent
                    .map_or_else(|| tr("sem leitura").into(), |n| format!("{n}%"))
            ));
        }
        if levels.len() > 2 {
            label.push_str(&tr_format!(", mais {}", levels.len() - 2));
        }
        label
    }
}

// A regular EDIT cannot be painted as a child of the per-pixel layered island.
// This owned popup exists only for an explicit rename, leaving WS_EX_NOACTIVATE intact.
pub(super) struct Editor {
    pub hwnd: HWND,
    field: HWND,
    _font: windows_core::Owned<HFONT>,
    id: u64,
    original: String,
    source: Action,
    previous: HWND,
    previous_thread: u32,
    error: bool,
}

unsafe extern "system" fn field_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    owner: usize,
) -> LRESULT {
    let host = GetParent(hwnd).unwrap_or_default();
    match msg {
        WM_KEYDOWN if wp.0 == VK_RETURN.0 as usize || wp.0 == VK_ESCAPE.0 as usize => {
            let _ = PostMessageW(
                Some(HWND(owner as _)),
                FINISH,
                WPARAM(usize::from(wp.0 == VK_RETURN.0 as usize)),
                LPARAM(host.0 as _),
            );
            return LRESULT(0);
        }
        WM_CHAR if matches!(wp.0, 13 | 27) => return LRESULT(0),
        WM_KILLFOCUS => {
            let _ = PostMessageW(
                Some(HWND(owner as _)),
                FINISH,
                WPARAM(0),
                LPARAM(host.0 as _),
            );
        }
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

unsafe extern "system" fn host_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_CTLCOLOREDIT {
        let dc = HDC(wp.0 as _);
        let _ = SetTextColor(dc, COLORREF(0x00f7f7f7));
        let _ = SetBkColor(dc, COLORREF(0x00272220));
        let _ = SetDCBrushColor(dc, COLORREF(0x00272220));
        return LRESULT(GetStockObject(DC_BRUSH).0 as _);
    }
    if msg == WM_CLOSE {
        if let Ok(owner) = GetWindow(hwnd, GW_OWNER) {
            let _ = PostMessageW(Some(owner), FINISH, WPARAM(0), LPARAM(hwnd.0 as _));
        }
        return LRESULT(0);
    }
    DefSubclassProc(hwnd, msg, wp, lp)
}

impl Drop for Editor {
    fn drop(&mut self) {
        unsafe {
            if !self.field.is_invalid() {
                let _ = RemoveWindowSubclass(self.field, Some(field_proc), 1);
            }
            // Never reactivate a window after the user has already switched away.
            if !self.previous.is_invalid()
                && GetForegroundWindow() == self.hwnd
                && GetWindowThreadProcessId(self.previous, None) == self.previous_thread
                && IsWindowVisible(self.previous).as_bool()
                && !IsIconic(self.previous).as_bool()
            {
                let _ = SetForegroundWindow(self.previous);
            }
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

impl Editor {
    unsafe fn open(
        owner: HWND,
        scale: f32,
        id: u64,
        original: &str,
        name: &str,
        source: Action,
        interactive: bool,
    ) -> Result<Self> {
        let px = |v: f32| (scale * v).round() as i32;
        let mut r = RECT::default();
        GetWindowRect(owner, &mut r)?;
        let font = windows_core::Owned::new(CreateFontW(
            -px(15.),
            0,
            0,
            0,
            500,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        ));
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("STATIC"),
            &HSTRING::from(tr("Nome na Ilha")),
            WS_POPUP | WS_CLIPCHILDREN,
            r.left + px(34.),
            r.top + px(65.),
            px(432.),
            px(23.),
            Some(owner),
            None,
            None,
            None,
        )?;
        let previous = if interactive {
            GetForegroundWindow()
        } else {
            HWND::default()
        };
        let previous_thread = if previous.is_invalid() {
            0
        } else {
            GetWindowThreadProcessId(previous, None)
        };
        let mut editor = Self {
            hwnd,
            field: HWND::default(),
            _font: font,
            id,
            original: original.into(),
            source,
            error: false,
            previous,
            previous_thread,
        };
        let field = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("EDIT"),
            &HSTRING::from(name),
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            0,
            0,
            px(432.),
            px(23.),
            Some(hwnd),
            None,
            None,
            None,
        )?;
        editor.field = field;
        SetWindowSubclass(hwnd, Some(host_proc), 1, 0).ok()?;
        SetWindowSubclass(field, Some(field_proc), 1, owner.0 as _).ok()?;
        SendMessageW(
            field,
            WM_SETFONT,
            Some(WPARAM(editor._font.0 as _)),
            Some(LPARAM(1)),
        );
        SendMessageW(field, EM_SETLIMITTEXT, Some(WPARAM(LIMIT)), None);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        if interactive {
            let _ = SetForegroundWindow(hwnd);
            if GetForegroundWindow() != hwnd {
                return Err(Error::from_hresult(E_ACCESSDENIED));
            }
        } else {
            let _ = SetActiveWindow(hwnd);
        }
        let _ = SetFocus(Some(field));
        if GetFocus() != field {
            return Err(Error::from_hresult(E_FAIL));
        }
        SendMessageW(field, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        Ok(editor)
    }
}

impl App {
    pub(super) unsafe fn verify_editor(&self, name: &str, key: VIRTUAL_KEY) -> Result<()> {
        let Some(e) = &self.editor else {
            return Err(Error::new(E_FAIL, tr("Edição não abriu")));
        };
        if self.shell || GetFocus() != e.field {
            return Err(Error::from_hresult(E_FAIL));
        }
        SetWindowTextW(e.field, &HSTRING::from(name))?;
        SendMessageW(e.field, WM_KEYDOWN, Some(WPARAM(key.0 as _)), None);
        Ok(())
    }
    pub(super) unsafe fn begin_name(&mut self, id: u64) {
        let Some(source) = self.submenu.as_ref().map(|m| m.kind) else {
            return;
        };
        let Some(original) = (match source {
            Action::Bluetooth => self
                .bluetooth_devices
                .as_ref()
                .and_then(|r| r.as_ref().ok())
                .and_then(|list| list.iter().find(|b| b.id == id))
                .map(|b| b.name.as_str()),
            Action::Batteries => self
                .batteries
                .levels
                .iter()
                .find(|b| b.id == id)
                .map(|b| b.name.as_str()),
            _ => None,
        }) else {
            return;
        };
        let name = self.aliases.display(id, original);
        let initial = if valid(name) { name } else { "" };
        if let Some(editor) = report(
            tr("Renomear"),
            Editor::open(
                self.hwnd,
                self.scale(),
                id,
                original,
                initial,
                source,
                self.shell,
            ),
        ) {
            self.editor = Some(editor);
            self.show_page(Action::RenameBattery);
        } else if let Some(row) = self.submenu.as_mut().and_then(|m| {
            m.rows
                .iter_mut()
                .find(|r| matches!(r.target,Target::Battery(key,_) if id==key))
        }) {
            row.detail = tr("Sem foco para editar · tente novamente").into();
            self.dirty();
        }
    }

    pub(super) fn rename_rows(&self) -> Vec<Row> {
        let Some(e) = &self.editor else {
            return Vec::new();
        };
        vec![
            Row::new(Target::Info, tr("Nome na Ilha"), ""),
            Row::new(
                Target::ResetBattery,
                tr("Restaurar nome original"),
                if e.error {
                    tr("Falha ao salvar. Verifique o nome ou a pasta da Ilha")
                } else {
                    &e.original
                },
            ),
        ]
    }

    pub(super) unsafe fn reset_name(&mut self) {
        if let Some(e) = &self.editor {
            if SetWindowTextW(e.field, w!("")).is_ok() {
                self.finish_name(true);
            }
        }
    }

    pub(super) unsafe fn cancel_name(&mut self) {
        if self.editor.is_some() {
            self.finish_name(false);
        }
    }

    pub(super) unsafe fn finish_name(&mut self, save: bool) {
        if let Some(e) = &mut self.editor {
            if save {
                let mut buf = [0u16; LIMIT + 2];
                SetLastError(ERROR_SUCCESS);
                let count = GetWindowTextW(e.field, &mut buf) as usize;
                let name = if count == 0
                    && (GetLastError() != ERROR_SUCCESS || !IsWindow(Some(e.field)).as_bool())
                {
                    None
                } else {
                    String::from_utf16(&buf[..count]).ok()
                };
                let path = self.shell.then(Aliases::path);
                let ok = name.is_some_and(|s| {
                    report(
                        tr("Salvar apelido"),
                        self.aliases.save(
                            e.id,
                            if s.trim() == e.original { "" } else { &s },
                            path.as_deref(),
                        ),
                    )
                    .is_some()
                });
                if !ok {
                    e.error = true;
                    self.rebuild_submenu(false);
                    return;
                }
            }
            let source = e.source;
            if source == Action::Bluetooth {
                self.request_bluetooth();
            }
            self.show_page(source);
            if source == Action::Batteries {
                self.refresh_batteries();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Consultas reais aos receptores e ao Windows, apelidos em arquivo temporário"]
    fn saved_names_match_a_second_device_discovery() {
        // Keep the process MTA alive between queries, as app::run does.
        let _apartment = crate::media::Apartment::new().unwrap();
        let discover = || {
            std::thread::spawn(|| {
                let _thread = crate::media::Apartment::new().unwrap();
                let mut devices = system::peripherals::read(true);
                let bt = system::bluetooth_devices().unwrap();
                println!("Sistema · {} entradas Bluetooth", bt.len());
                for d in bt {
                    assert!(d.connected || d.battery.is_none());
                    if d.connected {
                        assert!(devices.iter().any(|b| b.id == d.id));
                    } else {
                        devices.push(Battery {
                            id: d.id,
                            name: d.name,
                            kind: d.kind,
                            percent: None,
                        });
                    }
                }
                devices
            })
            .join()
            .unwrap()
        };
        let dir = std::env::temp_dir().join(format!("ilha-releitura-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("apelidos.txt");
        let levels = discover();
        assert!(!levels.is_empty());
        let mut aliases = Aliases::default();
        for (n, b) in levels.iter().enumerate() {
            aliases
                .save(b.id, &format!("Teste {}", n + 1), Some(&path))
                .unwrap();
        }
        drop(aliases);
        let loaded = Aliases::read(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
        let second = discover();
        let mut matched = 0;
        for b in second.iter().rev() {
            if let Some(i) = levels.iter().position(|d| d.id == b.id) {
                assert!(loaded.label(b) == format!("Teste {}", i + 1));
                matched += 1;
            }
        }
        println!(
            "Apelidos recuperados em nova descoberta · {matched}/{}",
            levels.len()
        );
        assert_eq!(matched, levels.len());
    }

    #[test]
    fn names_survive_reload_and_are_scoped_to_identity() {
        let path =
            std::env::temp_dir().join(format!("ilha-baterias-{}-teste.txt", std::process::id()));
        assert!(!path.exists());
        let mut levels = diagnostics::battery_samples();
        let mut aliases = Aliases::default();
        aliases
            .save(levels[3].id, "  Sofá = 1  ", Some(&path))
            .unwrap();
        aliases
            .save(levels[4].id, "Escritório", Some(&path))
            .unwrap();
        levels.swap(3, 4);
        let mut aliases = Aliases::read(&path).unwrap();
        assert_eq!(aliases.label(&levels[4]), "Sofá = 1");
        assert_eq!(aliases.label(&levels[3]), "Escritório");
        assert!(aliases.save(levels[3].id, "a\nb", Some(&path)).is_err());
        assert!(aliases
            .save(levels[3].id, &"x".repeat(LIMIT + 1), Some(&path))
            .is_err());
        aliases.save(levels[4].id, "", Some(&path)).unwrap();
        let aliases = Aliases::read(&path).unwrap();
        assert_eq!(aliases.label(&levels[4]), "Controle");
        assert_eq!(aliases.label(&levels[3]), "Escritório");
        let data = std::fs::read_to_string(&path).unwrap();
        assert!(!data.contains("Controle"));
        std::fs::write(&path, format!("{data}{data}")).unwrap();
        assert!(Aliases::read(&path).is_err());
        std::fs::remove_file(path).unwrap();
    }
}
