//! Windows: HTTPS through WinHTTP with the user's proxy settings. Redirects are followed by hand so
//! every hop is checked against the channel's allow-list.
use super::{manifest::Channel, NetError};
use std::{
    ffi::c_void,
    io::Write,
    time::{Duration, Instant},
};
use url::Url;

type Internet = *mut c_void;
#[link(name = "winhttp")]
unsafe extern "system" {
    fn WinHttpOpen(
        agent: *const u16,
        access: u32,
        proxy: *const u16,
        bypass: *const u16,
        flags: u32,
    ) -> Internet;
    fn WinHttpConnect(session: Internet, host: *const u16, port: u16, reserved: u32) -> Internet;
    fn WinHttpOpenRequest(
        connection: Internet,
        verb: *const u16,
        path: *const u16,
        version: *const u16,
        referer: *const u16,
        accept: *const *const u16,
        flags: u32,
    ) -> Internet;
    fn WinHttpSetOption(handle: Internet, option: u32, value: *const c_void, len: u32) -> i32;
    fn WinHttpSetTimeouts(
        handle: Internet,
        resolve: i32,
        connect: i32,
        send: i32,
        receive: i32,
    ) -> i32;
    fn WinHttpSendRequest(
        request: Internet,
        headers: *const u16,
        headers_len: u32,
        optional: *const c_void,
        optional_len: u32,
        total: u32,
        context: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(request: Internet, reserved: *mut c_void) -> i32;
    fn WinHttpQueryHeaders(
        request: Internet,
        info: u32,
        name: *const u16,
        buffer: *mut c_void,
        len: *mut u32,
        index: *mut u32,
    ) -> i32;
    fn WinHttpReadData(request: Internet, buffer: *mut c_void, len: u32, read: *mut u32) -> i32;
    fn WinHttpCloseHandle(handle: Internet) -> i32;
}

const ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
const FLAG_SECURE: u32 = 0x0080_0000;
const OPTION_REDIRECT_POLICY: u32 = 88;
const OPTION_DISABLE_FEATURE: u32 = 63;
const QUERY_STATUS_CODE: u32 = 19;
const QUERY_CONTENT_LENGTH: u32 = 5;
const QUERY_LOCATION: u32 = 33;
const QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

struct Handle(Internet);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn handle(raw: Internet) -> Result<Handle, NetError> {
    if raw.is_null() {
        Err(NetError::Failed)
    } else {
        Ok(Handle(raw))
    }
}
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

pub fn get(channel: &Channel, url: &str, limit: u64, download: bool) -> Result<Vec<u8>, NetError> {
    let mut bytes = Vec::new();
    transfer_cancellable(channel, url, limit, download, &mut bytes, || false)?;
    Ok(bytes)
}

pub fn transfer_cancellable(
    channel: &Channel,
    url: &str,
    limit: u64,
    download: bool,
    writer: &mut impl Write,
    cancelled: impl Fn() -> bool,
) -> Result<u64, NetError> {
    let check_cancelled = || {
        if cancelled() {
            Err(NetError::Cancelled)
        } else {
            Ok(())
        }
    };
    check_cancelled()?;
    let null = std::ptr::null();
    // AUTOMATIC_PROXY uses user/system proxy configuration including PAC; never DEFAULT_PROXY.
    let session = handle(unsafe {
        WinHttpOpen(
            wide("AgentCD-Updater/1").as_ptr(),
            ACCESS_TYPE_AUTOMATIC_PROXY,
            null,
            null,
            0,
        )
    })?;
    if unsafe { WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 15_000) } == 0 {
        return Err(NetError::Failed);
    }
    let start = Instant::now();
    let mut target = url.to_string();
    for hop in 0..=5 {
        check_cancelled()?;
        if !channel.allow(&target, download, hop > 0) {
            return Err(NetError::Untrusted);
        }
        let parsed = Url::parse(&target).map_err(|_| NetError::Failed)?;
        let host = parsed
            .host_str()
            .ok_or(NetError::Failed)?
            .trim_matches(['[', ']']);
        let connection = handle(unsafe {
            WinHttpConnect(
                session.0,
                wide(host).as_ptr(),
                parsed.port_or_known_default().ok_or(NetError::Failed)?,
                0,
            )
        })?;
        let resource = match parsed.query() {
            Some(query) => format!("{}?{}", parsed.path(), query),
            None => parsed.path().into(),
        };
        let request = handle(unsafe {
            WinHttpOpenRequest(
                connection.0,
                wide("GET").as_ptr(),
                wide(&resource).as_ptr(),
                null,
                null,
                std::ptr::null(),
                if parsed.scheme() == "https" {
                    FLAG_SECURE
                } else {
                    0
                },
            )
        })?;
        let never: u32 = 0;
        let disable_cookies: u32 = 1;
        check_cancelled()?;
        unsafe {
            if WinHttpSetOption(
                request.0,
                OPTION_REDIRECT_POLICY,
                (&never as *const u32).cast(),
                4,
            ) == 0
                || WinHttpSetOption(
                    request.0,
                    OPTION_DISABLE_FEATURE,
                    (&disable_cookies as *const u32).cast(),
                    4,
                ) == 0
                || WinHttpSendRequest(request.0, null, 0, std::ptr::null(), 0, 0, 0) == 0
                || WinHttpReceiveResponse(request.0, std::ptr::null_mut()) == 0
            {
                return Err(NetError::Failed);
            }
        }
        let status = number_header(&request, QUERY_STATUS_CODE)?;
        check_cancelled()?;
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if hop == 5 {
                return Err(NetError::Failed);
            }
            let location = text_header(&request, QUERY_LOCATION)?;
            target = parsed
                .join(&location)
                .map_err(|_| NetError::Failed)?
                .to_string();
            continue;
        }
        if status != 200 {
            return Err(NetError::Failed);
        }
        if number_header(&request, QUERY_CONTENT_LENGTH)
            .is_ok_and(|length| u64::from(length) > limit)
        {
            return Err(NetError::TooLarge);
        }
        let mut count = 0u64;
        let mut buffer = [0u8; 32 * 1024];
        loop {
            check_cancelled()?;
            if start.elapsed() > Duration::from_secs(300) {
                return Err(NetError::Failed);
            }
            let mut read = 0;
            if unsafe {
                WinHttpReadData(
                    request.0,
                    buffer.as_mut_ptr().cast(),
                    buffer.len() as u32,
                    &mut read,
                )
            } == 0
            {
                return Err(NetError::Failed);
            }
            check_cancelled()?;
            if read == 0 {
                return Ok(count);
            }
            count = count.checked_add(u64::from(read)).ok_or(NetError::Failed)?;
            if count > limit {
                return Err(NetError::TooLarge);
            }
            writer
                .write_all(&buffer[..read as usize])
                .map_err(|_| NetError::Write)?;
        }
    }
    Err(NetError::Failed)
}

fn number_header(request: &Handle, info: u32) -> Result<u32, NetError> {
    let mut value = 0u32;
    let mut len = 4;
    if unsafe {
        WinHttpQueryHeaders(
            request.0,
            info | QUERY_FLAG_NUMBER,
            std::ptr::null(),
            (&mut value as *mut u32).cast(),
            &mut len,
            std::ptr::null_mut(),
        )
    } == 0
    {
        Err(NetError::Failed)
    } else {
        Ok(value)
    }
}

fn text_header(request: &Handle, info: u32) -> Result<String, NetError> {
    let mut buffer = [0u16; 4096];
    let mut len = (buffer.len() * 2) as u32;
    if unsafe {
        WinHttpQueryHeaders(
            request.0,
            info,
            std::ptr::null(),
            buffer.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(NetError::Failed);
    }
    String::from_utf16(&buffer[..len as usize / 2]).map_err(|_| NetError::Failed)
}
