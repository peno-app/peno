//! Process identity shared by the installer privilege check and private file ACLs.

use std::io;
use std::mem::size_of_val;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::null_mut;
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

pub(crate) fn process_token() -> io::Result<OwnedHandle> {
    let mut token = null_mut();
    // SAFETY: OpenProcessToken initializes one owned handle on success.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(OwnedHandle::from_raw_handle(token))
    }
}

/// Do not run package lifecycle scripts with administrator privileges.
pub fn is_elevated() -> io::Result<bool> {
    let token = process_token()?;
    let mut info = TOKEN_ELEVATION::default();
    let mut size = 0;
    // SAFETY: the output is a correctly sized TOKEN_ELEVATION for this class.
    unsafe {
        if GetTokenInformation(
            token.as_raw_handle(),
            TokenElevation,
            (&raw mut info).cast(),
            size_of_val(&info) as u32,
            &mut size,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(info.TokenIsElevated != 0)
}
