use super::{display_event, fps_trace, FrameEvent};
use crate::i18n::tr;
use std::{ffi::c_void, os::windows::ffi::OsStringExt, path::PathBuf, ptr};
use windows::{
    core::{s, w, PCSTR, PCWSTR},
    Win32::{
        Foundation::{FreeLibrary, HMODULE},
        System::{
            LibraryLoader::{
                GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            },
            Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY},
        },
    },
};

type Handle = *mut c_void;
type Status = i32;
const CAPACITY: usize = 512;
const METRICS: [i32; 4] = [1, 7, 24, 17];

// ABI and metric IDs from PresentMonAPI.h, SDK API 3.3 through 3.4.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Element {
    metric: i32,
    stat: i32,
    device: u32,
    array: u32,
    offset: u64,
    size: u64,
}

#[repr(C)]
#[derive(Default)]
struct Version {
    major: u16,
    minor: u16,
    patch: u16,
    tag: [u8; 22],
    hash: [u8; 8],
    config: [u8; 4],
}

struct Library(HMODULE);

impl Drop for Library {
    fn drop(&mut self) {
        let _ = unsafe { FreeLibrary(self.0) };
    }
}

struct Api {
    version: unsafe extern "C" fn(*mut Version) -> Status,
    open: unsafe extern "C" fn(*mut Handle) -> Status,
    close: unsafe extern "C" fn(Handle) -> Status,
    start: unsafe extern "C" fn(Handle, u32) -> Status,
    stop: unsafe extern "C" fn(Handle, u32) -> Status,
    register: unsafe extern "C" fn(Handle, *mut Handle, *mut Element, u64, *mut u32) -> Status,
    consume: unsafe extern "C" fn(Handle, u32, *mut u8, *mut u32) -> Status,
    free: unsafe extern "C" fn(Handle) -> Status,
    _library: Library,
}

fn installed_path() -> Result<Vec<u16>, &'static str> {
    let mut buffer = [0u16; 1024];
    let mut bytes = size_of_val(&buffer) as u32;
    let code = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Intel\\PresentMon\\Service"),
            w!("sharedMiddlewarePath"),
            RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if code.0 != 0 {
        fps_trace(format_args!("etapa=registro-sdk win32={}", code.0));
        return Err(tr("Serviço oficial do PresentMon não encontrado"));
    }
    let Some(end) = buffer.iter().position(|ch| *ch == 0) else {
        return Err(tr("Caminho do SDK do PresentMon inválido"));
    };
    let path = PathBuf::from(std::ffi::OsString::from_wide(&buffer[..end]));
    if !path.is_absolute()
        || !path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("PresentMonAPI2.dll"))
    {
        return Err(tr("Caminho do SDK do PresentMon inválido"));
    }
    Ok(buffer[..=end].to_vec())
}

impl Api {
    fn load() -> Result<Self, &'static str> {
        let path = installed_path()?;
        let library = Library(
            unsafe {
                LoadLibraryExW(
                    PCWSTR(path.as_ptr()),
                    None,
                    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
                )
            }
            .map_err(|error| {
                fps_trace(format_args!(
                    "etapa=carregar-sdk hresult={:#x}",
                    error.code().0
                ));
                tr("Biblioteca do PresentMon instalada não carregou")
            })?,
        );
        let symbol = |name: PCSTR| {
            unsafe { GetProcAddress(library.0, name) }.ok_or(tr("SDK do PresentMon incompatível"))
        };
        macro_rules! endpoint {
            ($name:literal, $type:ty) => {
                unsafe {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, $type>(symbol(s!(
                        $name
                    ))?)
                }
            };
        }
        Ok(Self {
            version: endpoint!(
                "pmGetApiVersion",
                unsafe extern "C" fn(*mut Version) -> Status
            ),
            open: endpoint!("pmOpenSession", unsafe extern "C" fn(*mut Handle) -> Status),
            close: endpoint!("pmCloseSession", unsafe extern "C" fn(Handle) -> Status),
            start: endpoint!(
                "pmStartTrackingProcess",
                unsafe extern "C" fn(Handle, u32) -> Status
            ),
            stop: endpoint!(
                "pmStopTrackingProcess",
                unsafe extern "C" fn(Handle, u32) -> Status
            ),
            register: endpoint!(
                "pmRegisterFrameQuery",
                unsafe extern "C" fn(Handle, *mut Handle, *mut Element, u64, *mut u32) -> Status
            ),
            consume: endpoint!(
                "pmConsumeFrames",
                unsafe extern "C" fn(Handle, u32, *mut u8, *mut u32) -> Status
            ),
            free: endpoint!("pmFreeFrameQuery", unsafe extern "C" fn(Handle) -> Status),
            _library: library,
        })
    }
}

fn check(status: Status, stage: &'static str, reason: &'static str) -> Result<(), &'static str> {
    fps_trace(format_args!("etapa={stage} pm_status={status}"));
    if status == 0 {
        Ok(())
    } else {
        Err(reason)
    }
}

pub(super) struct Service {
    api: Api,
    session: Handle,
    query: Handle,
    tracked: Option<u32>,
    offsets: [usize; METRICS.len()],
    stride: usize,
    data: Vec<u64>,
}

impl Service {
    pub(super) fn open() -> Result<Self, &'static str> {
        let api = Api::load()?;
        let mut version = Version::default();
        check(
            unsafe { (api.version)(&mut version) },
            "versao-sdk",
            tr("SDK do PresentMon incompatível"),
        )?;
        fps_trace(format_args!(
            "api={}.{}.{}",
            version.major, version.minor, version.patch
        ));
        if version.major != 3 || version.minor < 3 {
            return Err(tr(
                "FPS requer API 3.3 ou mais recente da série 3 do PresentMon",
            ));
        }
        let mut this = Self {
            api,
            session: ptr::null_mut(),
            query: ptr::null_mut(),
            tracked: None,
            offsets: [0; METRICS.len()],
            stride: 0,
            data: Vec::new(),
        };
        check(
            unsafe { (this.api.open)(&mut this.session) },
            "conectar-servico",
            tr("Serviço do PresentMon não respondeu"),
        )?;
        let mut query = METRICS.map(|metric| Element {
            metric,
            ..Default::default()
        });
        let mut stride = 0;
        check(
            unsafe {
                (this.api.register)(
                    this.session,
                    &mut this.query,
                    query.as_mut_ptr(),
                    query.len() as u64,
                    &mut stride,
                )
            },
            "registrar-consulta",
            tr("Consulta de quadros rejeitada pelo PresentMon"),
        )?;
        if !(32..=512).contains(&stride)
            || stride % 8 != 0
            || query
                .iter()
                .any(|e| e.size != 8 || e.offset % 8 != 0 || e.offset > u64::from(stride - 8))
        {
            return Err(tr("Formato de quadros do SDK do PresentMon incompatível"));
        }
        this.stride = stride as usize / 8;
        this.offsets = query.map(|e| e.offset as usize / 8);
        this.data.resize(this.stride * CAPACITY, 0);
        fps_trace(format_args!(
            "etapa=formato-sdk stride={stride} campos={:?}",
            this.offsets
        ));
        Ok(this)
    }

    pub(super) fn track(&mut self, pid: u32) -> Result<(), &'static str> {
        self.untrack();
        fps_trace(format_args!("origem=servico pid={pid}"));
        check(
            unsafe { (self.api.start)(self.session, pid) },
            "rastrear-pid",
            tr("Serviço não conseguiu rastrear o processo"),
        )?;
        self.tracked = Some(pid);
        Ok(())
    }

    pub(super) fn untrack(&mut self) {
        if let Some(pid) = self.tracked.take() {
            let status = unsafe { (self.api.stop)(self.session, pid) };
            fps_trace(format_args!("etapa=parar-pid pid={pid} pm_status={status}"));
        }
    }

    pub(super) fn frames(
        &mut self,
        frequency: f64,
        mut emit: impl FnMut(FrameEvent),
    ) -> Result<(), &'static str> {
        let Some(pid) = self.tracked else {
            return Ok(());
        };
        let [chain, start, latency, displayed] = self.offsets;
        let mut total = 0;
        let mut accepted = 0;
        // Bound backlog work to a finite number of batches per worker tick.
        for _ in 0..4 {
            let mut count = CAPACITY as u32;
            let status = unsafe {
                (self.api.consume)(self.query, pid, self.data.as_mut_ptr().cast(), &mut count)
            };
            // The service has to open the stream asynchronously after tracking begins.
            if status == 8 {
                fps_trace(format_args!(
                    "etapa=aguardar-stream pid={pid} pm_status={status}"
                ));
                break;
            }
            if status != 0 || count as usize > CAPACITY {
                fps_trace(format_args!(
                    "etapa=ler-sdk pid={pid} pm_status={status} linhas={count}"
                ));
                return Err(tr(
                    "Serviço do PresentMon interrompeu a leitura do processo",
                ));
            }
            total += count;
            for frame in self.data.chunks_exact(self.stride).take(count as usize) {
                if let Some(event) = display_event(
                    frame[chain],
                    (frame[start] as f64) * 1000.0 / frequency,
                    f64::from_bits(frame[latency]),
                    f64::from_bits(frame[displayed]),
                ) {
                    accepted += 1;
                    emit(event);
                }
            }
            if count < CAPACITY as u32 {
                break;
            }
        }
        fps_trace(format_args!(
            "etapa=quadros-sdk pid={pid} lidos={total} exibidos={accepted}"
        ));
        Ok(())
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.untrack();
        unsafe {
            if !self.query.is_null() {
                (self.api.free)(self.query);
            }
            if !self.session.is_null() {
                (self.api.close)(self.session);
            }
        }
    }
}
