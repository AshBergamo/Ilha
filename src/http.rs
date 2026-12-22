//! Bounded TLS requests to fixed services. No stored cookies, automatic credentials or arbitrary redirects.
use crate::i18n::tr;
use std::{
    ffi::c_void,
    ptr,
    sync::Weak,
    time::{Duration, Instant},
};
use windows::{
    core::{w, Error, Result, HSTRING, PCWSTR},
    Win32::{
        Foundation::{E_FAIL, HTTP_E_STATUS_NOT_FOUND},
        Networking::WinHttp::*,
    },
};

struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> Result<Self> {
        if p.is_null() {
            Err(Error::from_thread())
        } else {
            Ok(Self(p))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn get(
    host: PCWSTR,
    path: &str,
    limit: usize,
    allow_asset: bool,
    asset_owner: Option<&Weak<()>>,
) -> Result<Vec<u8>> {
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("Obsidiana"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            None,
            None,
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 3000, 4000, 4000, 5000)?;
        let conn = Handle::new(WinHttpConnect(session.0, host, 443, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            conn.0,
            w!("GET"),
            &HSTRING::from(path),
            None,
            None,
            ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSetOption(
            Some(request.0),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(&WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes()),
        )?;
        WinHttpSetOption(
            Some(request.0),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&(WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES).to_ne_bytes()),
        )?;
        WinHttpSetOption(
            Some(request.0),
            WINHTTP_OPTION_AUTOLOGON_POLICY,
            Some(&WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH.to_ne_bytes()),
        )?;
        if asset_owner.is_some_and(|owner| owner.strong_count() == 0) {
            return Err(Error::from(E_FAIL));
        }
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, ptr::null_mut())?;
        let mut code = 0u32;
        let mut len = 4;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            None,
            Some(ptr::addr_of_mut!(code).cast()),
            &mut len,
            ptr::null_mut(),
        )?;
        if allow_asset && matches!(code, 301 | 302 | 303 | 307 | 308) {
            let mut location = [0u16; 8192];
            let mut size = std::mem::size_of_val(&location) as u32;
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_LOCATION,
                None,
                Some(location.as_mut_ptr().cast()),
                &mut size,
                ptr::null_mut(),
            )?;
            let url = String::from_utf16(&location[..size as usize / 2])
                .map_err(|_| Error::from(E_FAIL))?;
            let resource = asset_path(&url).ok_or_else(|| Error::from(E_FAIL))?;
            return get(
                w!("release-assets.githubusercontent.com"),
                resource,
                limit,
                false,
                asset_owner,
            );
        }
        if code == 404 {
            return Err(Error::from(HTTP_E_STATUS_NOT_FOUND));
        }
        if code != 200 {
            return Err(Error::new(E_FAIL, format!("HTTP {code}")));
        }
        let mut body = Vec::new();
        let mut buf = [0u8; 8192];
        let start = Instant::now();
        loop {
            let mut n = 0;
            WinHttpReadData(request.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n)?;
            if n == 0 {
                break;
            }
            if body.len() + n as usize > limit
                || start.elapsed() > Duration::from_secs(if limit > 1_048_576 { 60 } else { 10 })
            {
                return Err(Error::new(E_FAIL, tr("Limite de resposta excedido")));
            }
            body.extend_from_slice(&buf[..n as usize]);
        }
        Ok(body)
    }
}

pub fn text(host: PCWSTR, path: &str, limit: usize) -> Result<HSTRING> {
    let bytes = get(host, path, limit, false, None)?;
    let text =
        std::str::from_utf8(&bytes).map_err(|_| Error::new(E_FAIL, tr("Resposta inválida")))?;
    Ok(HSTRING::from(text))
}

// Only the asset request may follow one redirect, and only to GitHub's HTTPS release CDN.
fn asset_path(location: &str) -> Option<&str> {
    let path = location.strip_prefix("https://release-assets.githubusercontent.com")?;
    (path.starts_with("/github-production-release-asset/")
        && path.len() < 8192
        && path
            .bytes()
            .all(|c| c.is_ascii_graphic() && !matches!(c, b'#' | b'\\')))
    .then_some(path)
}
pub fn asset(path: &str, limit: usize, owner: &Weak<()>) -> Result<Vec<u8>> {
    get(w!("github.com"), path, limit, true, Some(owner))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_expected_release_cdn_may_serve_setup() {
        for s in ["http://release-assets.githubusercontent.com/github-production-release-asset/1","https://release-assets.githubusercontent.com.example.org/github-production-release-asset/1","https://release-assets.githubusercontent.com@evil.example/foo","https://release-assets.githubusercontent.com/unknown","https://release-assets.githubusercontent.com/github-production-release-asset/1\r\nCookie:x"] {
            assert_eq!(asset_path(s),None);
        }
        assert_eq!(asset_path("https://release-assets.githubusercontent.com/github-production-release-asset/1/abc?q=2"),Some("/github-production-release-asset/1/abc?q=2"));
    }
}
