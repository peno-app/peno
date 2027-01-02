//! Protected DACL granting only the process user access, independent of the
//! containing directory's inherited ACL. Never use the read-only attribute as
//! a substitute for access control.

use std::fs::{File, OpenOptions};
use std::io;
use std::mem::{size_of, size_of_val};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Security::Authorization::{SE_FILE_OBJECT, SetSecurityInfo};
use windows_sys::Win32::Security::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::SystemServices::FILE_PERSISTENT_ACLS;

pub(super) fn create(path: &Path) -> io::Result<File> {
    // Exclusive from creation until the DACL has been installed and all
    // writes have completed. Even a permissive parent cannot grant a reader.
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .access_mode(FILE_GENERIC_WRITE | FILE_READ_ATTRIBUTES | WRITE_DAC)
        .share_mode(0)
        .open(path)
}

pub(super) fn open_existing(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .access_mode(WRITE_DAC | FILE_READ_ATTRIBUTES | READ_CONTROL)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(file)
}

// TOKEN_USER is followed by the variable-length SID, which must stay alive
// until AddAccessAllowedAce has copied it into the ACL.
#[repr(C)]
struct User {
    token: TOKEN_USER,
    sid: [u8; SECURITY_MAX_SID_SIZE as usize],
}

fn user() -> io::Result<Box<User>> {
    let token = crate::windows::process_token()?;
    // The returned SID pointer points into this allocation; keep it stable.
    let mut user = Box::new(User {
        token: TOKEN_USER::default(),
        sid: [0; SECURITY_MAX_SID_SIZE as usize],
    });
    let mut len = 0;
    // SAFETY: the buffer is aligned for TOKEN_USER and sized for the largest SID.
    unsafe {
        if GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            (&raw mut *user).cast(),
            size_of::<User>() as u32,
            &mut len,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(user)
}

pub(super) fn protect(file: &File) -> io::Result<()> {
    let user = user()?;
    let handle = file.as_raw_handle();
    let mut flags = 0;
    // One ACL header, one DWORD-aligned allow ACE, and room for the user's SID.
    let mut storage = [0u32;
        (size_of::<ACL>() + size_of::<ACCESS_ALLOWED_ACE>() + SECURITY_MAX_SID_SIZE as usize)
            .div_ceil(4)];
    let acl = storage.as_mut_ptr().cast::<ACL>();
    // SAFETY: the handle stays open, storage is DWORD aligned, and the ACL
    // and SID are live for the duration of the synchronous calls.
    unsafe {
        if GetVolumeInformationByHandleW(
            handle,
            null_mut(),
            0,
            null_mut(),
            null_mut(),
            &mut flags,
            null_mut(),
            0,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        if flags & FILE_PERSISTENT_ACLS == 0 {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "state storage requires persistent ACLs",
            ));
        }
        if InitializeAcl(acl, size_of_val(&storage) as u32, ACL_REVISION) == 0
            || AddAccessAllowedAce(acl, ACL_REVISION, FILE_ALL_ACCESS, user.token.User.Sid) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let error = SetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            acl,
            null(),
        );
        if error != 0 {
            return Err(io::Error::from_raw_os_error(error as i32));
        }
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn assert_private(path: &Path) {
    let file = File::open(path).unwrap();
    let user = user().unwrap();
    let mut descriptor = [0usize; 128];
    let raw = descriptor.as_mut_ptr().cast();
    let mut size = 0;
    // SAFETY: inspect the self-relative descriptor only after successful reads.
    unsafe {
        assert_ne!(
            GetKernelObjectSecurity(
                file.as_raw_handle(),
                DACL_SECURITY_INFORMATION,
                raw,
                size_of_val(&descriptor) as u32,
                &mut size
            ),
            0
        );
        let (mut control, mut revision) = (0, 0);
        assert_ne!(
            GetSecurityDescriptorControl(raw, &mut control, &mut revision),
            0
        );
        assert_ne!(control & SE_DACL_PROTECTED, 0);
        let (mut present, mut defaulted, mut acl) = (0, 0, null_mut());
        assert_ne!(
            GetSecurityDescriptorDacl(raw, &mut present, &mut acl, &mut defaulted),
            0
        );
        assert!(present != 0 && !acl.is_null());
        assert_eq!((*acl).AceCount, 1);
        let mut ace = null_mut();
        assert_ne!(GetAce(acl, 0, &mut ace), 0);
        let ace = &*ace.cast::<ACCESS_ALLOWED_ACE>();
        assert_eq!(ace.Mask, FILE_ALL_ACCESS);
        assert_ne!(
            EqualSid(
                (&raw const ace.SidStart).cast_mut().cast(),
                user.token.User.Sid
            ),
            0
        );
    }
}
