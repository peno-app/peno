//! A process-owned Windows power request, independent of the engine's thread.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::System::Power::{
    PowerClearRequest, PowerCreateRequest, PowerRequestSystemRequired, PowerSetRequest,
};
use windows_sys::Win32::System::Threading::{
    POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
};

pub(super) struct SystemRequest(OwnedHandle);

impl SystemRequest {
    pub(super) fn new() -> io::Result<Self> {
        let mut reason: Vec<u16> = "Peno remote control is enabled\0".encode_utf16().collect();
        let context = REASON_CONTEXT {
            Version: windows_sys::Win32::System::SystemServices::POWER_REQUEST_CONTEXT_VERSION,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 {
                SimpleReasonString: reason.as_mut_ptr(),
            },
        };
        // SAFETY: the context points to a live NUL-terminated UTF-16 buffer.
        // Take ownership only on success; never request display or away mode.
        unsafe {
            let raw = PowerCreateRequest(&context);
            if raw == INVALID_HANDLE_VALUE || raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            let request = OwnedHandle::from_raw_handle(raw);
            if PowerSetRequest(raw, PowerRequestSystemRequired) == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(request))
        }
    }
}

impl Drop for SystemRequest {
    fn drop(&mut self) {
        // SAFETY: exactly one successful Set per live handle. Closing the
        // handle also releases the request if the daemon exits unexpectedly.
        unsafe {
            PowerClearRequest(self.0.as_raw_handle(), PowerRequestSystemRequired);
        }
    }
}
