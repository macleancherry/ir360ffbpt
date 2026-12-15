//! TR7: one HTTPS request to GitHub Releases at start. Notify only.

use std::ffi::c_void;
use std::sync::Arc;

use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetTimeouts,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::shared::Shared;
use crate::version::{Version, newer};

const HOST: &str = "api.github.com";
const MAX_BODY: usize = 2 << 20;

/// `owner/repo` from the package's repository URL.
pub fn repo() -> &'static str {
    env!("CARGO_PKG_REPOSITORY").trim_start_matches("https://github.com/")
}

pub fn release_url(tag: &str) -> String {
    format!("https://github.com/{}/releases/tag/{tag}", repo())
}

/// Check in the background and store a newer tag in `shared.update`.
pub fn spawn_check(shared: Arc<Shared>) {
    let _ = std::thread::Builder::new()
        .name("update".into())
        .spawn(move || {
            let current = env!("CARGO_PKG_VERSION");
            // Beta testers see betas; everyone else only full releases.
            let path = match Version::parse(current) {
                Some(v) if v.is_prerelease() => format!("/repos/{}/releases?per_page=20", repo()),
                _ => format!("/repos/{}/releases/latest", repo()),
            };
            match get(&path) {
                Ok(body) => match newer(current, &body) {
                    Some(tag) => {
                        log::info!("update available: {tag}");
                        *shared.update.lock().unwrap() = Some(tag);
                    }
                    None => log::info!("ffb360 is up to date"),
                },
                Err(e) => log::info!("update check failed: {e}"),
            }
        });
}

/// Owned WinHTTP handle.
struct H(*mut c_void);

impl Drop for H {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: a live WinHTTP handle, closed once.
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

fn check(h: *mut c_void, what: &str) -> Result<H, String> {
    if h.is_null() {
        Err(format!(
            "{what}: {}",
            windows::core::Error::from_thread().message()
        ))
    } else {
        Ok(H(h))
    }
}

fn get(path: &str) -> Result<String, String> {
    let agent = HSTRING::from(format!("ffb360/{}", env!("CARGO_PKG_VERSION")));
    // SAFETY: strings outlive each call; handles are closed by H's Drop.
    unsafe {
        let session = check(
            WinHttpOpen(
                &agent,
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            ),
            "open",
        )?;
        let _ = WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 10_000);
        let conn = check(
            WinHttpConnect(session.0, &HSTRING::from(HOST), 443, 0),
            "connect",
        )?;
        let req = check(
            WinHttpOpenRequest(
                conn.0,
                w!("GET"),
                &HSTRING::from(path),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE | WINHTTP_OPEN_REQUEST_FLAGS(0),
            ),
            "request",
        )?;
        let headers: Vec<u16> = "Accept: application/vnd.github+json\r\n"
            .encode_utf16()
            .collect();
        WinHttpSendRequest(req.0, Some(&headers), None, 0, 0, 0).map_err(|e| e.message())?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut()).map_err(|e| e.message())?;
        let mut status = 0u32;
        let mut len = size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status as *mut u32).cast()),
            &mut len,
            std::ptr::null_mut(),
        )
        .map_err(|e| e.message())?;
        if status != 200 {
            return Err(format!("HTTP {status}"));
        }
        let mut body = Vec::new();
        let mut chunk = [0u8; 16 * 1024];
        loop {
            let mut read = 0u32;
            WinHttpReadData(
                req.0,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &mut read,
            )
            .map_err(|e| e.message())?;
            if read == 0 || body.len() > MAX_BODY {
                break;
            }
            body.extend_from_slice(&chunk[..read as usize]);
        }
        Ok(String::from_utf8_lossy(&body).into_owned())
    }
}
