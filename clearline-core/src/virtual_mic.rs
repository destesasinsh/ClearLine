use crate::{ClearLineError, ClearLineResult};

pub const CLEARLINE_CONTROL_PATH: &str = r"\\.\ClearLineControl";
pub const CLEARLINE_PING_MAGIC: u32 = 0x436C_7243;
pub const CLEARLINE_PING_VERSION: u32 = 1;

const FILE_DEVICE_UNKNOWN: u32 = 0x0000_0022;
const METHOD_BUFFERED: u32 = 0;
const FILE_ANY_ACCESS: u32 = 0;
const CLEARLINE_IOCTL_INDEX: u32 = 0x801;
pub const IOCTL_CLEARLINE_PING: u32 = ctl_code(
    FILE_DEVICE_UNKNOWN,
    CLEARLINE_IOCTL_INDEX,
    METHOD_BUFFERED,
    FILE_ANY_ACCESS,
);

const fn ctl_code(device_type: u32, function: u32, method: u32, access: u32) -> u32 {
    (device_type << 16) | (access << 14) | (function << 2) | method
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClearLinePingResponse {
    magic: u32,
    version: u32,
    sample_rate_hz: u32,
    channels: u32,
}

impl ClearLinePingResponse {
    pub fn magic(self) -> u32 {
        self.magic
    }

    pub fn version(self) -> u32 {
        self.version
    }

    pub fn sample_rate_hz(self) -> u32 {
        self.sample_rate_hz
    }

    pub fn channels(self) -> u32 {
        self.channels
    }

    pub fn validate(self) -> ClearLineResult<Self> {
        if self.magic != CLEARLINE_PING_MAGIC {
            return Err(ClearLineError::VirtualMicControl(format!(
                "unexpected ping magic 0x{:08x}",
                self.magic
            )));
        }
        if self.version != CLEARLINE_PING_VERSION {
            return Err(ClearLineError::VirtualMicControl(format!(
                "unsupported ping version {}",
                self.version
            )));
        }
        Ok(self)
    }
}

#[derive(Debug, Clone)]
pub struct VirtualMicControl {
    path: String,
}

impl VirtualMicControl {
    pub fn new() -> Self {
        Self::with_path(CLEARLINE_CONTROL_PATH)
    }

    pub fn with_path(path: impl Into<String>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn ping(&self) -> ClearLineResult<ClearLinePingResponse> {
        platform_ping(&self.path)
    }
}

impl Default for VirtualMicControl {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(windows)]
fn platform_ping(path: &str) -> ClearLineResult<ClearLinePingResponse> {
    use std::{mem, ptr};

    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;

    let wide_path = to_wide_null(path);
    let handle = unsafe {
        CreateFileW(
            wide_path.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            ptr::null(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            ptr::null_mut(),
        )
    };

    if handle == INVALID_HANDLE_VALUE {
        return Err(last_error("CreateFileW", path));
    }

    let mut response = ClearLinePingResponse {
        magic: 0,
        version: 0,
        sample_rate_hz: 0,
        channels: 0,
    };
    let mut bytes_returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_CLEARLINE_PING,
            ptr::null(),
            0,
            &mut response as *mut ClearLinePingResponse as *mut _,
            mem::size_of::<ClearLinePingResponse>() as u32,
            &mut bytes_returned,
            ptr::null_mut(),
        )
    };
    let device_io_error = if ok == 0 {
        Some(last_error("DeviceIoControl(IOCTL_CLEARLINE_PING)", path))
    } else {
        None
    };

    unsafe {
        CloseHandle(handle);
    }

    if let Some(error) = device_io_error {
        return Err(error);
    }

    if bytes_returned as usize != mem::size_of::<ClearLinePingResponse>() {
        return Err(ClearLineError::VirtualMicControl(format!(
            "ping returned {} bytes, expected {}",
            bytes_returned,
            mem::size_of::<ClearLinePingResponse>()
        )));
    }

    response.validate()
}

#[cfg(windows)]
fn last_error(operation: &str, path: &str) -> ClearLineError {
    use windows_sys::Win32::Foundation::GetLastError;

    let code = unsafe { GetLastError() };
    ClearLineError::VirtualMicControl(format!("{operation} failed for {path}: Win32 error {code}"))
}

#[cfg(windows)]
fn to_wide_null(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(not(windows))]
fn platform_ping(path: &str) -> ClearLineResult<ClearLinePingResponse> {
    Err(ClearLineError::VirtualMicControl(format!(
        "ClearLine virtual microphone control path {path} is only available on Windows"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ioctl_code_matches_driver_contract() {
        assert_eq!(IOCTL_CLEARLINE_PING, 0x0022_2004);
    }

    #[test]
    fn ping_response_validates_magic_and_version() {
        let response = ClearLinePingResponse {
            magic: CLEARLINE_PING_MAGIC,
            version: CLEARLINE_PING_VERSION,
            sample_rate_hz: 48_000,
            channels: 1,
        };

        assert_eq!(response.validate().unwrap().sample_rate_hz(), 48_000);
    }

    #[test]
    fn ping_response_rejects_wrong_magic() {
        let response = ClearLinePingResponse {
            magic: 0,
            version: CLEARLINE_PING_VERSION,
            sample_rate_hz: 48_000,
            channels: 1,
        };

        let error = response.validate().unwrap_err();
        assert!(error.to_string().contains("unexpected ping magic"));
    }
}
