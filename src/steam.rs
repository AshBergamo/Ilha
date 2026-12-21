use crate::activity::{steam_signal, SIGNAL};
use std::{
    collections::HashMap,
    io::Read,
    path::{Component, Path, PathBuf, Prefix},
    sync::mpsc,
    time::{Duration, Instant},
};
use windows::{
    core::w,
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::Registry::*,
        UI::WindowsAndMessaging::PostMessageW,
    },
};
fn drive_path(path: &Path) -> bool {
    path.is_absolute()
        && matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
}
fn root() -> Option<PathBuf> {
    std::env::var_os("ILHA_STEAM")
        .map(PathBuf::from)
        .or_else(registry_path)
        .filter(|path| drive_path(path))
}
fn registry_path() -> Option<PathBuf> {
    let mut buf = [0u16; 1024];
    let mut bytes = std::mem::size_of_val(&buf) as u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Valve\\Steam"),
            w!("SteamPath"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
        .ok()
        .ok()?;
    }
    Some(String::from_utf16_lossy(&buf[..buf.iter().position(|v| *v == 0)?]).into())
}
fn fields(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines().filter_map(|line| {
        let mut values = line.split('"');
        let key = values.nth(1)?;
        Some((key, values.nth(1)?))
    })
}
fn read(p: &Path) -> Option<String> {
    let mut data = String::new();
    let file = std::fs::File::open(p).ok()?;
    if file.metadata().ok()?.len() > 1024 * 1024 {
        return None;
    }
    file.take(1024 * 1024).read_to_string(&mut data).ok()?;
    Some(data)
}
fn paths(base: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![base.join("steamapps")];
    if let Some(text) = read(&dirs[0].join("libraryfolders.vdf")) {
        for (_, path) in fields(&text).filter(|(key, _)| *key == "path") {
            let path = PathBuf::from(path.replace("\\\\", "\\")).join("steamapps");
            if drive_path(&path) && !dirs.contains(&path) {
                dirs.push(path)
            }
        }
    }
    dirs
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    Downloading(u64, u64),
    Installing,
    Done,
    Idle,
}
fn parse(s: &str) -> Option<State> {
    let get = |name: &str| fields(s).find(|(k, _)| *k == name)?.1.parse::<u64>().ok();
    let flags = get("StateFlags")?;
    if flags & 512 != 0 {
        return Some(State::Idle);
    }
    if flags & 1048576 != 0 {
        let n = get("BytesDownloaded")?;
        let total = get("BytesToDownload")?;
        if total > 0 && n > total {
            return None;
        }
        return Some(State::Downloading(n, total));
    }
    if flags & (2097152 | 4194304) != 0 {
        return Some(State::Installing);
    }
    if flags & 4 != 0
        && flags & (256 | 1024 | 2097152 | 4194304) == 0
        && get("UpdateResult").unwrap_or(0) == 0
    {
        return Some(State::Done);
    }
    Some(State::Idle)
}
#[derive(Default)]
struct Scan {
    cache: HashMap<PathBuf, (std::time::SystemTime, State)>,
    previous: Option<usize>,
}
impl Scan {
    fn update(&mut self, dirs: &[PathBuf]) -> Option<usize> {
        let mut next = HashMap::new();
        let mut done = false;
        let mut to_get = 0u128;
        let mut got = 0u128;
        let mut unknown = false;
        let mut signal = None;
        for file in dirs
            .iter()
            .filter_map(|p| p.read_dir().ok())
            .flatten()
            .flatten()
        {
            let p = file.path();
            if !file
                .file_name()
                .to_str()
                .is_some_and(|n| n.starts_with("appmanifest_") && n.ends_with(".acf"))
            {
                continue;
            }
            let Ok(time) = file.metadata().and_then(|m| m.modified()) else {
                continue;
            };
            let prior = self.cache.get(&p);
            let state = if let Some((_, cached)) = prior.filter(|(at, _)| *at == time) {
                *cached
            } else if let Some(s) = read(&p).and_then(|s| parse(&s)) {
                s
            } else {
                continue;
            };
            match state {
                State::Downloading(n, total) => {
                    if total == 0 {
                        unknown = true
                    }
                    got += n as u128;
                    to_get += total as u128;
                }
                State::Installing
                    if matches!(prior, Some((_, State::Downloading(..) | State::Installing)))
                        && self.previous.is_some() =>
                {
                    unknown = true
                }
                State::Done
                    if matches!(prior, Some((_, State::Downloading(..) | State::Installing))) =>
                {
                    done = true
                }
                _ => {}
            }
            next.insert(p, (time, state));
        }
        if unknown || to_get > 0 {
            signal = Some(steam_signal(
                (!unknown).then(|| (got * 100 / to_get).min(99) as u8),
                false,
            ));
        }
        self.cache = next;
        let old = self.previous;
        self.previous = signal;
        if old == signal {
            return None;
        }
        Some(signal.unwrap_or(if done { steam_signal(None, true) } else { 401 }))
    }
}
pub fn probe() {
    if let Some(base) = root() {
        let dirs = paths(&base);
        let mut scan = Scan::default();
        let now = Instant::now();
        let state = scan.update(&dirs);
        println!("Steam · {} bibliotecas, {} manifestos reconhecidos · transferência ativa {} · leitura inicial {:.2} ms",dirs.len(),scan.cache.len(),state.is_some(),now.elapsed().as_secs_f64()*1000.);
        let now = Instant::now();
        for _ in 0..5 {
            scan.update(&dirs);
        }
        println!(
            "Nova varredura com cache · média de {:.2} ms em 5 passagens",
            now.elapsed().as_secs_f64() * 200.
        );
    } else {
        println!("Steam indisponível")
    }
}
pub struct Watch {
    _stop: mpsc::Sender<()>,
}
impl Watch {
    pub fn start(hwnd: HWND) -> Option<Self> {
        let base = root()?;
        let hwnd = hwnd.0 as usize;
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("ilha-steam".into())
            .spawn(move || {
                if !base.join("steamapps").is_dir() {
                    return;
                }
                let mut scan = Scan::default();
                let mut dirs = vec![];
                let mut round = 0;
                loop {
                    if round == 0 {
                        dirs = paths(&base)
                    }
                    if let Some(signal) = scan.update(&dirs) {
                        unsafe {
                            let _ = PostMessageW(
                                Some(HWND(hwnd as *mut _)),
                                SIGNAL,
                                WPARAM(signal),
                                LPARAM(0),
                            );
                        }
                    }
                    round = (round + 1) % 20;
                    if !matches!(
                        rx.recv_timeout(Duration::from_secs(if scan.previous.is_some() {
                            2
                        } else {
                            5
                        })),
                        Err(mpsc::RecvTimeoutError::Timeout)
                    ) {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self { _stop: tx })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn steam_roots_and_libraries_require_an_absolute_drive_path() {
        for path in [r"C:\Jogos\Steam", "D:/Meus Jogos/Steam"] {
            assert!(drive_path(Path::new(path)));
        }
        for path in [
            "Steam",
            r"C:Steam",
            r"\Steam",
            r"\\server\share\Steam",
            r"\\?\UNC\server\share\Steam",
            r"\\.\pipe\Steam",
        ] {
            assert!(!drive_path(Path::new(path)), "{path}");
        }
    }

    #[test]
    fn steam_folder_updates_do_not_replay_old_downloads() {
        let folder = std::env::temp_dir().join(format!("ilha-acf-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let file = folder.join("appmanifest_1.acf");
        let mut scan = Scan::default();
        let dirs = std::slice::from_ref(&folder);
        std::fs::write(&file, "\"StateFlags\" \"4\"").unwrap();
        assert_eq!(scan.update(dirs), None);
        for (state, signal) in [
            (1048576, Some(352)),
            (512, Some(401)),
            (1048576, Some(352)),
            (4, Some(400)),
        ] {
            std::thread::sleep(Duration::from_millis(25));
            std::fs::write(&file,format!("\"StateFlags\" \"{state}\"\n\"BytesDownloaded\" \"52\"\n\"BytesToDownload\" \"100\"")).unwrap();
            assert_eq!(scan.update(dirs), signal);
            assert_eq!(scan.update(dirs), None)
        }
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(folder).unwrap();
    }
    #[test]
    fn steam_download_pause_and_install() {
        let data =
            "\"StateFlags\" \"1048832\"\n\"BytesDownloaded\" \"52\"\n\"BytesToDownload\" \"100\"";
        assert_eq!(parse(data), Some(State::Downloading(52, 100)));
        assert_eq!(parse(&data.replace("1048832", "512")), Some(State::Idle));
        assert_eq!(parse(&data.replace("1048832", "4")), Some(State::Done));
        assert_eq!(
            parse(&data.replace("1048832", "2097152")),
            Some(State::Installing)
        );
        assert_eq!(parse(&data.replace("52", "120")), None)
    }
}
