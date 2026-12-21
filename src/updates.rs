//! No credentials or arbitrary URLs. The feed can offer a version, never grant trust.
use crate::http;
use std::{
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};
use windows::{
    core::{h, w, Error, Result, HSTRING, PCWSTR},
    Data::Json::{JsonArray, JsonObject},
    Win32::{
        Foundation::{E_FAIL, HWND},
        Security::{Cryptography::*, WinTrust::*},
        Storage::FileSystem::*,
        System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
        UI::WindowsAndMessaging::WM_APP,
    },
};

pub const READY: u32 = WM_APP + 61;
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const LIMIT: usize = 32 * 1024 * 1024;
const DAY: Duration = Duration::from_secs(86400);
const MAX_FEED: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Channel {
    #[default]
    Stable,
    Beta,
    Off,
}
impl Channel {
    pub fn next(self) -> Self {
        match self {
            Self::Stable => Self::Off,
            Self::Off => Self::Beta,
            Self::Beta => Self::Stable,
        }
    }
}

// Keep the fourth field aligned with the Windows file version used by package.ps1.
fn version(s: &str) -> Option<[u16; 4]> {
    let number = |t: &str| {
        if t.len() > 1 && t.starts_with('0') || !t.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        t.parse::<u16>().ok()
    };
    let (base, rev) = match s.split_once("-beta.") {
        Some((v, b)) => (v, number(b).filter(|&v| v != u16::MAX)?),
        None => (s, u16::MAX),
    };
    let mut parts = base.split('.');
    let fields = [
        number(parts.next()?)?,
        number(parts.next()?)?,
        number(parts.next()?)?,
        rev,
    ];
    parts.next().is_none().then_some(fields)
}
fn digest(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 || !hex.is_ascii() {
        return None;
    }
    let mut data = [0u8; 32];
    for (i, b) in data.iter_mut().enumerate() {
        let pair = &hex[i * 2..i * 2 + 2];
        if !pair.bytes().all(|d| d.is_ascii_hexdigit()) {
            return None;
        }
        *b = u8::from_str_radix(pair, 16).ok()?;
    }
    Some(data)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub version: String,
    key: [u16; 4],
    size: usize,
    sha: [u8; 32],
}
impl Offer {
    fn from_release(obj: JsonObject, channel: Channel) -> Option<Self> {
        if obj.GetNamedBoolean(h!("draft")).ok()? || channel == Channel::Off {
            return None;
        }
        let tag = obj.GetNamedString(h!("tag_name")).ok()?.to_string_lossy();
        let new = tag.strip_prefix('v')?;
        let key = version(new)?;
        let beta = key[3] != u16::MAX;
        if beta != obj.GetNamedBoolean(h!("prerelease")).ok()?
            || (channel == Channel::Stable && beta)
        {
            return None;
        }
        let filename = format!("Obsidiana-{new}-x64-Setup.exe");
        let assets = obj.GetNamedArray(h!("assets")).ok()?;
        let mut offer = None;
        for i in 0..assets.Size().ok()? {
            let asset = assets.GetObjectAt(i).ok()?;
            if asset.GetNamedString(h!("name")).ok()? != filename.as_str() {
                continue;
            }
            if offer.is_some() || asset.GetNamedString(h!("state")).ok()? != "uploaded" {
                return None;
            }
            let bytes = asset.GetNamedNumber(h!("size")).ok()?;
            if !(1.0..=LIMIT as f64).contains(&bytes) || bytes.fract() != 0. {
                return None;
            }
            let hash = asset.GetNamedString(h!("digest")).ok()?.to_string_lossy();
            let sha = digest(hash.strip_prefix("sha256:")?)?;
            offer = Some(Self {
                version: new.to_owned(),
                key,
                size: bytes as usize,
                sha,
            });
        }
        offer
    }
    pub fn page(&self) -> String {
        format!(
            "https://github.com/AshBergamo/Ilha/releases/tag/v{}",
            self.version
        )
    }
    fn check(&self, data: &[u8]) -> bool {
        if data.len() != self.size {
            return false;
        }
        let mut result = [0u8; 32];
        unsafe {
            BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut result).is_ok()
                && result == self.sha
        }
    }
}

fn select(releases: &JsonArray, channel: Channel, current: [u16; 4]) -> Result<Option<Offer>> {
    let mut latest: Option<Offer> = None;
    let mut malformed = false;
    for i in 0..releases.Size()? {
        let obj = releases.GetObjectAt(i)?;
        if obj.GetNamedBoolean(h!("draft"))? {
            continue;
        }
        let name = obj.GetNamedString(h!("tag_name"))?.to_string_lossy();
        let Some(key) = name.strip_prefix('v').and_then(version) else {
            continue;
        };
        if key <= current || (channel == Channel::Stable && key[3] != u16::MAX) {
            continue;
        }
        if let Some(offer) = Offer::from_release(obj, channel) {
            if latest.as_ref().is_none_or(|o| o.key < offer.key) {
                latest = Some(offer);
            }
        } else {
            malformed = true;
        }
    }
    if latest.is_none() && malformed {
        return Err(Error::from(E_FAIL));
    }
    Ok(latest)
}

fn lookup(channel: Channel) -> Result<Option<Offer>> {
    let current = version(VERSION).ok_or_else(|| Error::from(E_FAIL))?;
    // Stable is queried separately so a burst of beta releases cannot hide it.
    let path = if channel == Channel::Stable {
        "/repos/AshBergamo/Ilha/releases/latest"
    } else {
        "/repos/AshBergamo/Ilha/releases?per_page=30"
    };
    let body = http::text(w!("api.github.com"), path, MAX_FEED)?;
    let feed = if channel == Channel::Stable {
        let obj = JsonObject::Parse(&body)?;
        let item = Offer::from_release(obj, channel).ok_or_else(|| Error::from(E_FAIL))?;
        return Ok((item.key > current).then_some(item));
    } else {
        JsonArray::Parse(&body)?
    };
    select(&feed, channel, current)
}

// Do not trust a signer or a filename supplied by a release description.
// Both executables must validate with Windows and have the same leaf certificate.
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::windows::fs::OpenOptionsExt,
    path::PathBuf,
};
fn signer(file: &Path) -> Option<[u8; 32]> {
    let path = HSTRING::from(file);
    unsafe {
        let mut info = WINTRUST_FILE_INFO {
            cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
            pcwszFilePath: PCWSTR(path.as_ptr()),
            ..Default::default()
        };
        let mut data = WINTRUST_DATA {
            cbStruct: size_of::<WINTRUST_DATA>() as u32,
            dwUIChoice: WTD_UI_NONE,
            fdwRevocationChecks: WTD_REVOKE_WHOLECHAIN,
            dwProvFlags: WTD_DISABLE_MD2_MD4 | WTD_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT,
            dwUnionChoice: WTD_CHOICE_FILE,
            Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
            dwStateAction: WTD_STATEACTION_VERIFY,
            ..Default::default()
        };
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let status = WinVerifyTrust(
            HWND(-1isize as *mut _),
            &mut action,
            (&mut data as *mut WINTRUST_DATA).cast(),
        );
        let result = (|| {
            if status != 0 || data.hWVTStateData.is_invalid() {
                return None;
            }
            let state = WTHelperProvDataFromStateData(data.hWVTStateData);
            if state.is_null() {
                return None;
            }
            let signing = WTHelperGetProvSignerFromChain(state, 0, false, 0);
            if signing.is_null() {
                return None;
            }
            let cert = WTHelperGetProvCertFromChain(signing, 0).as_ref()?;
            if cert.pCert.is_null() || cert.fTestCert.as_bool() {
                return None;
            }
            let mut hash = [0u8; 32];
            let mut size = 32;
            CertGetCertificateContextProperty(
                cert.pCert,
                CERT_SHA256_HASH_PROP_ID,
                Some(hash.as_mut_ptr().cast()),
                &mut size,
            )
            .ok()?;
            (size == 32).then_some(hash)
        })();
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(
            HWND(-1isize as *mut _),
            &mut action,
            (&mut data as *mut WINTRUST_DATA).cast(),
        );
        result
    }
}

fn setup_version(file: &Path) -> Option<[u16; 4]> {
    let path = HSTRING::from(file);
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 || size > 1024 * 1024 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, data.as_mut_ptr().cast()).ok()?;
        let mut ptr = std::ptr::null_mut();
        let mut len = 0;
        if !VerQueryValueW(data.as_ptr().cast(), w!("\\"), &mut ptr, &mut len).as_bool()
            || ptr.is_null()
            || (len as usize) < size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let fixed = ptr.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        if fixed.dwSignature != 0xfeef04bd {
            return None;
        }
        let (ms, ls) = (fixed.dwFileVersionMS, fixed.dwFileVersionLS);
        Some([(ms >> 16) as u16, ms as u16, (ls >> 16) as u16, ls as u16])
    }
}

struct StagedFile {
    path: PathBuf,
    launched: bool,
}
impl Drop for StagedFile {
    fn drop(&mut self) {
        if !self.launched {
            let _ = std::fs::remove_file(&self.path);
            if let Some(dir) = self.path.parent() {
                let _ = std::fs::remove_dir(dir);
            }
        }
    }
}
pub struct Verified {
    // Fields drop in declaration order. Release the sharing lock before unlinking.
    _guard: File,
    file: StagedFile,
    pub version: String,
}
impl Verified {
    // Called only from the explicit second button. Hold the read-only handle through CreateProcess.
    pub fn launch(&mut self) -> Result<()> {
        if self.file.launched {
            return Err(Error::from(E_FAIL));
        }
        std::process::Command::new(&self.file.path)
            .current_dir(self.file.path.parent().ok_or_else(|| Error::from(E_FAIL))?)
            .spawn()?;
        self.file.launched = true;
        Ok(())
    }
}
fn stage(offer: &Offer, publisher: [u8; 32], directory: &Path) -> Result<Verified> {
    let request = format!(
        "/AshBergamo/Ilha/releases/download/v{0}/Obsidiana-{0}-x64-Setup.exe",
        offer.version
    );
    let bytes = http::asset(&request, offer.size)?;
    if !offer.check(&bytes) {
        return Err(Error::from(E_FAIL));
    }
    std::fs::create_dir_all(directory)?;
    let dir = directory.join(format!(
        "setup-{:032x}",
        unsafe { windows::Win32::System::Com::CoCreateGuid()? }.to_u128()
    ));
    std::fs::create_dir(&dir)?;
    let path = dir.join("Obsidiana-Setup.exe");
    let file;
    {
        let mut output = OpenOptions::new()
            .create_new(true)
            .write(true)
            .share_mode(0)
            .open(&path)?;
        file = StagedFile {
            path: path.clone(),
            launched: false,
        };
        output.write_all(&bytes)?;
        output.sync_all()?;
    }
    drop(bytes);
    let mut guard = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .open(&path)?;
    let mut data = Vec::with_capacity(offer.size);
    (&mut guard)
        .take(offer.size as u64 + 1)
        .read_to_end(&mut data)?;
    if !offer.check(&data)
        || signer(&path) != Some(publisher)
        || setup_version(&path) != Some(offer.key)
    {
        return Err(Error::from(E_FAIL));
    }
    Ok(Verified {
        file,
        _guard: guard,
        version: offer.version.clone(),
    })
}

#[derive(Default)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    Unavailable,
    Current,
    Found(Offer),
    Downloading,
    Blocked(Offer),
    Ready(Verified),
}
#[derive(Default)]
pub struct Updates {
    pub status: Status,
    next: Option<Instant>,
    rx: Option<mpsc::Receiver<Status>>,
}

impl Updates {
    fn work(&mut self, hwnd: HWND, job: impl FnOnce() -> Status + Send + 'static) {
        let window = hwnd.0 as usize;
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        if std::thread::Builder::new()
            .name("obsidiana-updates".into())
            .spawn(move || {
                let state = unsafe {
                    if RoInitialize(RO_INIT_MULTITHREADED).is_ok() {
                        let result = job();
                        RoUninitialize();
                        result
                    } else {
                        Status::Unavailable
                    }
                };
                if tx.send(state).is_ok() {
                    crate::system::wake(window, READY)
                }
            })
            .is_err()
        {
            self.rx = None;
            self.status = Status::Unavailable;
        }
    }

    pub fn refresh(&mut self, hwnd: HWND, channel: Channel, force: bool) {
        if channel == Channel::Off
            || self.rx.is_some()
            || matches!(self.status, Status::Ready(_))
            || (!force && self.next.is_some_and(|n| Instant::now() < n))
        {
            return;
        }
        self.next = Some(Instant::now() + DAY);
        self.status = Status::Checking;
        self.work(hwnd, move || match lookup(channel) {
            Ok(Some(offer)) => Status::Found(offer),
            Ok(None) => Status::Current,
            Err(_) => Status::Unavailable,
        });
    }
    pub fn take(&mut self) -> bool {
        let Some(rx) = &self.rx else { return false };
        self.status = match rx.try_recv() {
            Ok(value) => value,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => Status::Unavailable,
        };
        self.rx = None;
        true
    }
    pub fn download(&mut self, hwnd: HWND, dir: PathBuf) {
        let Status::Found(offer) = &self.status else {
            return;
        };
        let offer = offer.clone();
        self.status = Status::Downloading;
        self.work(hwnd, move || {
            let Some(publisher) = std::env::current_exe().ok().as_deref().and_then(signer) else {
                return Status::Blocked(offer);
            };
            match stage(&offer, publisher, &dir) {
                Ok(v) => Status::Ready(v),
                Err(_) => Status::Blocked(offer),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(v: &str, beta: bool) -> String {
        format!(
            r#"{{"draft":false,"tag_name":"v{v}","prerelease":{beta},"assets":[{{"name":"Obsidiana-{v}-x64-Setup.exe","state":"uploaded","digest":"sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad","size":3}}]}}"#
        )
    }
    fn pick(text: &str, channel: Channel) -> Result<Option<Offer>> {
        let feed = JsonArray::Parse(&HSTRING::from(format!("[{text}]")))?;
        select(&feed, channel, version("0.23.0-beta.1").unwrap())
    }
    #[test]
    fn channels_version_integrity_and_rollback() {
        let stable = sample("0.23.0", false);
        let beta = sample("0.24.0-beta.3", true);
        let feeds = format!("{beta},{stable}");
        let offer = pick(&feeds, Channel::Stable).unwrap().unwrap();
        assert_eq!(offer.version, "0.23.0");
        assert_eq!(
            offer.page(),
            "https://github.com/AshBergamo/Ilha/releases/tag/v0.23.0"
        );
        assert!(offer.check(b"abc"));
        assert!(!offer.check(b"abd"));
        assert!(!offer.check(b"abc0"));
        assert_eq!(
            pick(&feeds, Channel::Beta).unwrap().unwrap().version,
            "0.24.0-beta.3"
        );
        assert!(pick(&beta, Channel::Stable).unwrap().is_none());
        assert!(pick(&sample("0.22.2", false), Channel::Stable)
            .unwrap()
            .is_none());
        assert!(pick(
            &stable.replace("\"draft\":false", "\"draft\":true"),
            Channel::Stable
        )
        .unwrap()
        .is_none());
        for invalid in [
            stable.replace("sha256", "bad"),
            stable.replace("-x64", "../bad"),
            stable.replace("\"size\":3", "\"size\":40000000"),
            sample("0.24.0", true),
        ] {
            assert!(pick(&invalid, Channel::Beta).is_err());
        }
        for bad in [
            "-1.2.3",
            "1.2.3.4",
            "1.02.3",
            "01.2.3",
            "1.2.3-beta.65535",
            "1/2.3.4",
            "1.2.3?x",
            "1.2.3-beta.3+tampered",
            "1.2.3\n",
        ] {
            assert!(version(bad).is_none());
        }
    }
    #[test]
    fn cancelled_setup_only_removes_the_owned_file() {
        let dir = std::env::temp_dir().join(format!("obsidiana-stage-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("fixture.tmp");
        let marker = dir.join("sentinel");
        std::fs::write(&path, b"controlled").unwrap();
        std::fs::write(&marker, b"keep").unwrap();
        drop(StagedFile {
            path: path.clone(),
            launched: false,
        });
        assert!(!path.exists() && marker.exists());
        std::fs::remove_file(marker).unwrap();
        std::fs::remove_dir(dir).unwrap();
        assert_eq!(Channel::Stable.next(), Channel::Off);
    }
    #[test]
    fn no_background_work_when_disabled_and_unsigned_files_are_rejected() {
        let mut check = Updates::default();
        check.refresh(HWND::default(), Channel::Off, true);
        assert!(check.rx.is_none());
        assert!(check.next.is_none());
        let test_file = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert!(signer(&test_file).is_none());
        assert!(setup_version(&test_file).is_none());
    }
}
