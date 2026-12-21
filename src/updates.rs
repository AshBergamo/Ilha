//! No credentials or arbitrary URLs. The feed can offer a version, never grant trust.
use crate::http;
use std::{
    path::Path,
    sync::{mpsc, Arc, Weak},
    time::{Duration, Instant},
};
use windows::{
    core::{h, w, Error, Result, HSTRING, PCWSTR},
    Data::Json::{JsonArray, JsonObject},
    Win32::{
        Foundation::{E_FAIL, HTTP_E_STATUS_NOT_FOUND, HWND},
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
    let (base, rev) = match s.split_once('-') {
        Some((v, suffix)) => {
            let (kind, n) = suffix.split_once('.')?;
            let revision = match (kind, number(n)?) {
                ("beta", n @ 0..=32767) => n,
                ("rc", n @ 1..=32767) => 32767 + n,
                _ => return None,
            };
            (v, revision)
        }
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
        let preview = key[3] != u16::MAX;
        if preview != obj.GetNamedBoolean(h!("prerelease")).ok()?
            || (channel == Channel::Stable && preview)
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

pub fn release_page(version: &str) -> String {
    format!("https://github.com/AshBergamo/Ilha/releases/tag/v{version}")
}

const LATEST: &str = "/repos/AshBergamo/Ilha/releases/latest";
const RELEASES: &str = "/repos/AshBergamo/Ilha/releases?per_page=30";

fn lookup(
    active: &Weak<()>,
    channel: Channel,
    current: [u16; 4],
    mut fetch: impl FnMut(&str) -> Result<HSTRING>,
    can_install: impl FnOnce() -> bool,
) -> Result<Status> {
    // Switching channel drops the sole owner. A pending response cannot start more work.
    let mut fetch_if_active = |path: &str| {
        if active.strong_count() == 0 {
            return Err(Error::from(E_FAIL));
        }
        let response = fetch(path);
        if active.strong_count() == 0 {
            return Err(Error::from(E_FAIL));
        }
        response
    };
    // GitHub returns 404 for both a private feed and a public repo with only previews.
    let feed = match channel {
        Channel::Off => return Ok(Status::Idle),
        Channel::Stable => match fetch_if_active(LATEST) {
            Ok(body) => {
                let obj = JsonObject::Parse(&body)?;
                let item = Offer::from_release(obj, channel).ok_or_else(|| Error::from(E_FAIL))?;
                return Ok(if item.key > current {
                    Status::offer(item, can_install())
                } else {
                    Status::Current
                });
            }
            Err(e) if e.code() == HTTP_E_STATUS_NOT_FOUND => {
                // Only test access. A release omitted from /latest must not become stable via this fallback.
                JsonArray::Parse(&fetch_if_active(RELEASES)?)?;
                return Ok(Status::NoRelease);
            }
            Err(e) => return Err(e),
        },
        Channel::Beta => fetch_if_active(RELEASES)?,
    };
    let feed = JsonArray::Parse(&feed)?;
    Ok(match select(&feed, channel, current)? {
        Some(item) => Status::offer(item, can_install()),
        None if feed.Size()? == 0 => Status::NoRelease,
        None => Status::Current,
    })
}

fn installed_publisher(exe: &Path) -> Option<[u8; 32]> {
    // A portable ZIP should never offer to install a second copy elsewhere.
    let mut marker = [0; 64];
    let mut input = File::open(exe.with_file_name("obsidiana.install")).ok()?;
    let len = input.metadata().ok()?.len();
    if len >= marker.len() as u64 {
        return None;
    }
    let bytes = &mut marker[..len as usize];
    input.read_exact(bytes).ok()?;
    if bytes.trim_ascii() != include_bytes!("../installer/obsidiana.install").trim_ascii() {
        return None;
    }
    signer(exe)
}

fn publisher() -> Option<[u8; 32]> {
    installed_publisher(&std::env::current_exe().ok()?)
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
            if signing.is_null() || (*signing).csCounterSigners == 0 {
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
        // Only our Inno Setup payload may run, even when other products share the signer.
        for (field, expected) in [
            (w!("\\StringFileInfo\\000004b0\\ProductName"), "Obsidiana"),
            (
                w!("\\StringFileInfo\\000004b0\\FileDescription"),
                "Obsidiana Setup",
            ),
        ] {
            if !VerQueryValueW(data.as_ptr().cast(), field, &mut ptr, &mut len).as_bool()
                || ptr.is_null()
                || !(1..=128).contains(&len)
            {
                return None;
            }
            let text = std::slice::from_raw_parts(ptr.cast::<u16>(), len as usize);
            if String::from_utf16(text.strip_suffix(&[0])?)
                .ok()?
                .trim_end()
                != expected
            {
                return None;
            }
        }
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
fn stage(
    offer: &Offer,
    publisher: [u8; 32],
    directory: &Path,
    active: &Weak<()>,
) -> Result<Verified> {
    let request = format!(
        "/AshBergamo/Ilha/releases/download/v{0}/Obsidiana-{0}-x64-Setup.exe",
        offer.version
    );
    let bytes = http::asset(&request, offer.size, active)?;
    if active.strong_count() == 0 {
        return Err(Error::from(E_FAIL));
    }
    verify_download(offer, publisher, directory, bytes)
}

fn verify_download(
    offer: &Offer,
    publisher: [u8; 32],
    directory: &Path,
    bytes: Vec<u8>,
) -> Result<Verified> {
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
    Inaccessible,
    NoRelease,
    Current,
    Manual(String),
    Found(Offer),
    Downloading,
    Blocked(Offer),
    Ready(Verified),
}

impl Status {
    fn offer(item: Offer, installable: bool) -> Self {
        if installable {
            Self::Found(item)
        } else {
            Self::Manual(item.version)
        }
    }

    fn from_lookup(result: Result<Self>) -> Self {
        match result {
            Ok(status) => status,
            Err(e) if e.code() == HTTP_E_STATUS_NOT_FOUND => Self::Inaccessible,
            Err(_) => Self::Unavailable,
        }
    }
}

#[derive(Default)]
pub struct Updates {
    active: Arc<()>,
    announced: Option<String>,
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
        let active = Arc::downgrade(&self.active);
        self.work(hwnd, move || {
            let Some(current) = version(VERSION) else {
                return Status::Unavailable;
            };
            Status::from_lookup(lookup(
                &active,
                channel,
                current,
                |path| http::text(w!("api.github.com"), path, MAX_FEED),
                || active.strong_count() > 0 && publisher().is_some(),
            ))
        });
    }
    pub fn new_announcement(&mut self) -> Option<&str> {
        let version = match &self.status {
            Status::Found(offer) => &offer.version,
            Status::Manual(version) => version,
            _ => return None,
        };
        if self.announced.as_ref() == Some(version) {
            return None;
        }
        self.announced = Some(version.clone());
        Some(version)
    }
    pub fn take(&mut self) -> bool {
        let Some(rx) = &self.rx else { return false };
        let checking = matches!(self.status, Status::Checking);
        self.status = match rx.try_recv() {
            Ok(value) => value,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => Status::Unavailable,
        };
        self.rx = None;
        if checking && matches!(self.status, Status::Unavailable) {
            // A sign-in before the network is ready should not cost a full day of updates.
            self.next = Some(Instant::now() + Duration::from_secs(3600));
        }
        true
    }
    pub fn download(&mut self, hwnd: HWND, dir: PathBuf) {
        let Status::Found(offer) = &self.status else {
            return;
        };
        let offer = offer.clone();
        self.status = Status::Downloading;
        let active = Arc::downgrade(&self.active);
        self.work(hwnd, move || {
            if active.strong_count() == 0 {
                return Status::Idle;
            }
            let Some(publisher) = publisher() else {
                return Status::Blocked(offer);
            };
            match stage(&offer, publisher, &dir, &active) {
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
    fn candidate_can_upgrade_to_stable_without_crossing_channels() {
        let rc = version("1.0.0-rc.1").expect("valid candidate");
        assert_eq!(rc, [1, 0, 0, 32768]);
        assert!(version("1.0.0-beta.32767").unwrap() < rc);
        assert!(rc < version("1.0.0-rc.2").unwrap());
        assert!(version("1.0.0-rc.32767").unwrap() < version("1.0.0").unwrap());
        let candidate = sample("1.0.0-rc.1", true);
        assert!(pick(&candidate, Channel::Stable).unwrap().is_none());
        assert_eq!(pick(&candidate, Channel::Beta).unwrap().unwrap().key, rc);
        let stable = sample("1.0.0", false);
        let feed = JsonArray::Parse(&HSTRING::from(format!("[{candidate},{stable}]"))).unwrap();
        for channel in [Channel::Stable, Channel::Beta] {
            assert_eq!(
                select(&feed, channel, rc).unwrap().unwrap().version,
                "1.0.0"
            );
            assert!(select(&feed, channel, version("1.0.0").unwrap())
                .unwrap()
                .is_none());
        }
        for invalid in [
            "1.0.0-rc.0",
            "1.0.0-rc.01",
            "1.0.0-rc.32768",
            "1.0.0-beta.32768",
            "1.0.0-RC.1",
        ] {
            assert!(version(invalid).is_none());
        }
    }

    #[test]
    fn channels_version_integrity_and_rollback() {
        let stable = sample("0.23.0", false);
        let beta = sample("0.24.0-beta.3", true);
        let feeds = format!("{beta},{stable}");
        let offer = pick(&feeds, Channel::Stable).unwrap().unwrap();
        assert_eq!(offer.version, "0.23.0");
        assert_eq!(
            release_page(&offer.version),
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
    fn inaccessible_empty_and_off_channels_do_not_offer_an_install() {
        let updates = Updates::default();
        let active = Arc::downgrade(&updates.active);
        let current = version("1.0.0-rc.1").unwrap();
        let missing = || Error::from(HTTP_E_STATUS_NOT_FOUND);
        let no_signer = || panic!("unexpected certificate check");
        let mut paths = vec![];
        let private = lookup(
            &active,
            Channel::Stable,
            current,
            |path| {
                paths.push(path.to_owned());
                Err(missing())
            },
            no_signer,
        );
        assert!(matches!(Status::from_lookup(private), Status::Inaccessible));
        assert_eq!(paths, [LATEST, RELEASES]);

        let previews = format!("[{}]", sample("1.1.0-rc.2", true));
        let empty = lookup(
            &active,
            Channel::Stable,
            current,
            |path| {
                if path == LATEST {
                    Err(missing())
                } else {
                    Ok(HSTRING::from(previews.as_str()))
                }
            },
            no_signer,
        );
        assert!(matches!(empty, Ok(Status::NoRelease)));
        let inconsistent = lookup(
            &active,
            Channel::Stable,
            current,
            |path| {
                if path == LATEST {
                    Err(missing())
                } else {
                    Ok(HSTRING::from(format!("[{}]", sample("2.0.0", false))))
                }
            },
            no_signer,
        );
        assert!(matches!(inconsistent, Ok(Status::NoRelease)));
        let failed = lookup(
            &active,
            Channel::Stable,
            current,
            |path| {
                assert_eq!(path, LATEST);
                Err(Error::from(E_FAIL))
            },
            no_signer,
        );
        assert!(matches!(Status::from_lookup(failed), Status::Unavailable));
        assert!(matches!(
            lookup(
                &active,
                Channel::Off,
                current,
                |_| unreachable!(),
                no_signer
            ),
            Ok(Status::Idle)
        ));
        assert!(matches!(
            lookup(
                &active,
                Channel::Beta,
                current,
                |_| Ok(HSTRING::from("[]")),
                no_signer
            ),
            Ok(Status::NoRelease)
        ));
    }

    #[test]
    fn unsigned_and_portable_offers_are_manual_and_only_announced_once() {
        let updates = Updates::default();
        let active = Arc::downgrade(&updates.active);
        let current = version("1.0.0-rc.1").unwrap();
        let fetch = |path: &str| {
            assert_eq!(path, LATEST);
            Ok(HSTRING::from(sample("1.0.0", false)))
        };
        let mut check = Updates {
            status: lookup(&active, Channel::Stable, current, fetch, || false).unwrap(),
            ..Default::default()
        };
        assert_eq!(check.new_announcement(), Some("1.0.0"));
        check.download(HWND::default(), PathBuf::new());
        assert!(check.rx.is_none() && matches!(check.status, Status::Manual(_)));
        check.status = lookup(&active, Channel::Stable, current, fetch, || true).unwrap();
        assert!(matches!(check.status, Status::Found(_)));
        assert!(check.new_announcement().is_none());
        check.status = lookup(
            &active,
            Channel::Beta,
            current,
            |path| {
                assert_eq!(path, RELEASES);
                Ok(HSTRING::from(format!("[{}]", sample("1.0.1-rc.2", true))))
            },
            || false,
        )
        .unwrap();
        assert_eq!(check.new_announcement(), Some("1.0.1-rc.2"));
        assert!(matches!(
            lookup(
                &active,
                Channel::Stable,
                version("1.0.0").unwrap(),
                fetch,
                || unreachable!()
            ),
            Ok(Status::Current)
        ));
        let now = Instant::now();
        check.next = Some(now + DAY);
        check.refresh(HWND::default(), Channel::Stable, false);
        assert!(check.rx.is_none());
    }

    #[test]
    fn disabling_while_waiting_stops_both_followup_paths() {
        for missing in [true, false] {
            let mut channel = Some(Updates::default());
            let active = Arc::downgrade(&channel.as_ref().unwrap().active);
            let mut calls = 0;
            let _result = lookup(
                &active,
                Channel::Stable,
                version("1.0.0-rc.1").unwrap(),
                |_| {
                    calls += 1;
                    drop(channel.take());
                    if missing {
                        Err(Error::from(HTTP_E_STATUS_NOT_FOUND))
                    } else {
                        Ok(HSTRING::from(sample("1.0.0", false)))
                    }
                },
                || panic!("publisher lookup after disabling"),
            );
            assert_eq!(calls, 1);
        }
    }

    #[test]
    fn transient_failure_waits_an_hour_without_spinning() {
        let (tx, rx) = mpsc::channel();
        let mut check = Updates {
            status: Status::Checking,
            rx: Some(rx),
            ..Default::default()
        };
        tx.send(Status::Unavailable).unwrap();
        let now = Instant::now();
        assert!(check.take());
        let next = check.next.unwrap();
        assert!(
            (now + Duration::from_secs(3600)..=Instant::now() + Duration::from_secs(3600))
                .contains(&next)
        );
        check.refresh(HWND::default(), Channel::Stable, false);
        assert!(check.rx.is_none());
    }

    #[test]
    #[ignore = "Explicit anonymous GitHub metadata check. No download or installation."]
    fn anonymous_release_channels() {
        let updates = Updates::default();
        let active = Arc::downgrade(&updates.active);
        let current = version(VERSION).unwrap();
        for channel in [Channel::Stable, Channel::Beta] {
            let status = Status::from_lookup(lookup(
                &active,
                channel,
                current,
                |path| http::text(w!("api.github.com"), path, MAX_FEED),
                || false,
            ));
            let result = match status {
                Status::Inaccessible => "inaccessible",
                Status::Current => "current",
                Status::Manual(_) => "newer release",
                Status::NoRelease => "no release",
                _ => panic!("feed check failed for {channel:?}"),
            };
            println!("{channel:?} metadata: {result}");
            assert_eq!(
                result == "inaccessible",
                std::env::var("OBSID_FEED").as_deref() == Ok("private")
            );
        }
    }

    #[test]
    #[ignore = "Requires a staged Windows package and the SDK. Never launches Setup."]
    fn packaged_setup_identity_and_windows_trust() {
        let fixture = |name| PathBuf::from(std::env::var_os(name).expect(name));
        let app = fixture("OBSID_APP");
        let setup = fixture("OBSID_SETUP");
        let sdk = fixture("OBSID_SIGNTOOL");
        assert_eq!(setup_version(&setup), Some(version(VERSION).unwrap()));
        assert!(setup_version(&app).is_none());
        assert!(setup_version(&sdk).is_none());
        let control = signer(&sdk).expect("Windows must trust the timestamped SDK control");
        assert!(installed_publisher(&app).is_none(), "ZIP must stay manual");
        let publisher = signer(&app);
        assert_eq!(
            publisher.is_some(),
            std::env::var("OBSID_SIGNATURE").as_deref() == Ok("signed")
        );
        assert_eq!(publisher, signer(&setup));

        let dir = std::env::temp_dir().join(format!("obsidiana-verify-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let installed = dir.join("Obsidiana.exe");
        std::fs::copy(&sdk, &installed).unwrap();
        let marker = dir.join("obsidiana.install");
        std::fs::write(&marker, b"unrelated").unwrap();
        assert!(installed_publisher(&installed).is_none());
        std::fs::write(&marker, include_bytes!("../installer/obsidiana.install")).unwrap();
        assert_eq!(installed_publisher(&installed), Some(control));
        std::fs::remove_file(installed).unwrap();
        std::fs::remove_file(marker).unwrap();

        let bytes = std::fs::read(&setup).unwrap();
        let mut offer = Offer {
            version: VERSION.into(),
            key: version(VERSION).unwrap(),
            size: bytes.len(),
            sha: [0; 32],
        };
        unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, &bytes, &mut offer.sha).unwrap() };
        assert!(verify_download(&offer, control, &dir, bytes.clone()).is_err());
        if let Some(trusted) = publisher {
            let staged = verify_download(&offer, trusted, &dir, bytes).unwrap();
            assert!(OpenOptions::new()
                .write(true)
                .open(&staged.file.path)
                .is_err());
            drop(staged);
        }
        std::fs::remove_dir(dir).expect("no residue after refusal or cancellation");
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
