//! Owned subprocesses only. The desktop's independent daemon is not a child job.

use std::io;
use std::process::{Child, Command};

/// Keep this guard alive until the child exits, then drop it **before** draining
/// pipes that may also have been inherited by grandchildren.
pub struct ProcessTree {
    #[cfg(windows)]
    job: std::os::windows::io::OwnedHandle,
}

pub fn spawn(command: &mut Command) -> io::Result<(Child, ProcessTree)> {
    let tree = ProcessTree::prepare(command)?;
    #[allow(unused_mut)]
    let mut child = command.spawn()?;
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        if let Err(error) = tree.attach(child.as_raw_handle(), child.id()) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
    }
    Ok((child, tree))
}

pub(crate) fn spawn_async(
    command: &mut tokio::process::Command,
) -> io::Result<(tokio::process::Child, ProcessTree)> {
    let tree = ProcessTree::prepare(command.as_std_mut())?;
    let child = command.kill_on_drop(true).spawn()?;
    #[cfg(windows)]
    tree.attach(
        child
            .raw_handle()
            .ok_or_else(|| io::Error::other("missing child handle"))?,
        child
            .id()
            .ok_or_else(|| io::Error::other("missing child id"))?,
    )?;
    Ok((child, tree))
}

impl ProcessTree {
    /// Consume the guard before waiting for EOF. On Windows this closes the
    /// last job handle, terminating any remaining descendants.
    pub fn finish(self) {}
}

#[cfg(not(windows))]
impl ProcessTree {
    fn prepare(_: &mut Command) -> io::Result<Self> {
        Ok(Self {})
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::mem::{size_of, size_of_val};
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
    use std::os::windows::process::CommandExt;
    use std::ptr::null;
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::Threading::*;

    impl ProcessTree {
        pub(super) fn prepare(command: &mut Command) -> io::Result<Self> {
            // The job handle is not inheritable. Even an abrupt daemon exit
            // closes the last handle and tears down the entire process tree.
            // SAFETY: the returned non-null handle is owned exactly once; the
            // limits pointer and size describe the same live Win32 structure.
            unsafe {
                let raw = CreateJobObjectW(null(), null());
                if raw.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let job = OwnedHandle::from_raw_handle(raw);
                let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                if SetInformationJobObject(
                    raw,
                    JobObjectExtendedLimitInformation,
                    (&raw const limits).cast(),
                    size_of_val(&limits) as u32,
                ) == 0
                {
                    return Err(io::Error::last_os_error());
                }
                // A fast npm.cmd must not launch node before assignment.
                command.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED);
                Ok(Self { job })
            }
        }

        pub(super) fn attach(&self, process: RawHandle, pid: u32) -> io::Result<()> {
            // Tokio exposes the process handle but not the initial thread.
            // A newly created suspended process has not run any user code yet.
            // SAFETY: the child and job are live throughout; own the snapshot
            // and thread handles and verify the thread's owner before resuming.
            unsafe {
                if AssignProcessToJobObject(self.job.as_raw_handle(), process) == 0 {
                    return Err(io::Error::last_os_error());
                }
                let raw = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
                if raw == INVALID_HANDLE_VALUE {
                    return Err(io::Error::last_os_error());
                }
                let snapshot = OwnedHandle::from_raw_handle(raw);
                let mut entry = THREADENTRY32 {
                    dwSize: size_of::<THREADENTRY32>() as u32,
                    ..Default::default()
                };
                let mut found = Thread32First(snapshot.as_raw_handle(), &mut entry);
                while found != 0 {
                    if entry.th32OwnerProcessID == pid {
                        let raw = OpenThread(
                            THREAD_SUSPEND_RESUME | THREAD_QUERY_LIMITED_INFORMATION,
                            0,
                            entry.th32ThreadID,
                        );
                        if raw.is_null() {
                            return Err(io::Error::last_os_error());
                        }
                        let thread = OwnedHandle::from_raw_handle(raw);
                        if GetProcessIdOfThread(thread.as_raw_handle()) != pid {
                            return Err(io::Error::other("child thread ownership changed"));
                        }
                        if ResumeThread(thread.as_raw_handle()) != 1 {
                            return Err(io::Error::other("could not resume suspended child"));
                        }
                        return Ok(());
                    }
                    found = Thread32Next(snapshot.as_raw_handle(), &mut entry);
                }
                Err(io::Error::other("missing suspended child thread"))
            }
        }
    }
}
