//! A child process whose whole tree can be killed: a Job Object with KILL_ON_JOB_CLOSE on
//! Windows (the child starts suspended and is resumed only once it is in the job), a process
//! group elsewhere.

use std::io;
use std::process::{Child, ChildStdout, Command, ExitStatus};

use crate::error::{ReadError, ReadResult};

pub(crate) struct Supervised {
    child: Child,
    reaped: bool,
    #[cfg(windows)]
    job: windows::Job,
}

impl Supervised {
    pub fn spawn(command: &mut Command) -> ReadResult<Supervised> {
        #[cfg(windows)]
        {
            windows::spawn(command)
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
            let child = command.spawn().map_err(|e| spawn_error(&e))?;
            Ok(Supervised {
                child,
                reaped: false,
            })
        }
        #[cfg(not(any(windows, unix)))]
        {
            let _ = command;
            Err(ReadError::Unsupported)
        }
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn take_stdout(&mut self) -> Option<ChildStdout> {
        self.child.stdout.take()
    }

    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        let status = self.child.try_wait()?;
        if status.is_some() {
            self.reaped = true;
        }
        Ok(status)
    }

    /// Kills the child and every descendant still in its job or process group.
    pub fn kill_tree(&mut self) {
        #[cfg(windows)]
        self.job.terminate();
        #[cfg(unix)]
        {
            let pgid = self.child.id() as libc::pid_t;
            if pgid > 0 {
                // SAFETY: plain syscall; a negative pid addresses the process group we created.
                unsafe {
                    libc::kill(-pgid, libc::SIGKILL);
                }
            }
        }
        if !self.reaped {
            let _ = self.child.kill();
        }
    }
}

impl Drop for Supervised {
    fn drop(&mut self) {
        self.kill_tree();
        if !self.reaped {
            let _ = self.child.wait();
        }
    }
}

fn spawn_error(error: &io::Error) -> ReadError {
    match error.kind() {
        io::ErrorKind::NotFound => ReadError::NotInstalled,
        kind => ReadError::Spawn(format!("{kind:?}")),
    }
}

#[cfg(windows)]
mod windows {
    use std::mem::{size_of, zeroed};
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    use std::ptr::null;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows_sys::Win32::System::Threading::{
        OpenThread, ResumeThread, CREATE_NO_WINDOW, CREATE_SUSPENDED, THREAD_SUSPEND_RESUME,
    };

    use super::{spawn_error, Supervised};
    use crate::error::{ReadError, ReadResult};

    pub(super) struct Job(HANDLE);

    // SAFETY: a job handle may be used and closed from any thread.
    unsafe impl Send for Job {}

    impl Job {
        fn new() -> ReadResult<Job> {
            // SAFETY: documented Win32 calls with valid arguments; the handle is owned by `Job`.
            unsafe {
                let handle = CreateJobObjectW(null(), null());
                if handle.is_null() {
                    return Err(ReadError::spawn("job object"));
                }
                let job = Job(handle);
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let ok = SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as *const _,
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                if ok == 0 {
                    return Err(ReadError::spawn("job limits"));
                }
                Ok(job)
            }
        }

        pub(super) fn terminate(&self) {
            // SAFETY: the handle is valid until drop.
            unsafe {
                TerminateJobObject(self.0, 1);
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: closing the owned handle kills whatever is left in the job.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    /// Resumes the (single) suspended thread of a freshly created process.
    fn resume(pid: u32) -> bool {
        // SAFETY: Toolhelp snapshot iteration with a correctly sized THREADENTRY32.
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                return false;
            }
            let mut entry: THREADENTRY32 = zeroed();
            entry.dwSize = size_of::<THREADENTRY32>() as u32;
            let mut resumed = 0;
            if Thread32First(snapshot, &mut entry) != 0 {
                loop {
                    if entry.th32OwnerProcessID == pid {
                        let thread = OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID);
                        if !thread.is_null() {
                            if ResumeThread(thread) != u32::MAX {
                                resumed += 1;
                            }
                            CloseHandle(thread);
                        }
                    }
                    if Thread32Next(snapshot, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snapshot);
            resumed > 0
        }
    }

    pub(super) fn spawn(command: &mut Command) -> ReadResult<Supervised> {
        let job = Job::new()?;
        command.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED);
        let mut child = command.spawn().map_err(|e| spawn_error(&e))?;
        // SAFETY: the child's process handle is valid while `child` lives.
        let assigned =
            unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle() as HANDLE) } != 0;
        if !assigned {
            let _ = child.kill();
            let _ = child.wait();
            return Err(ReadError::spawn("job assignment"));
        }
        let mut supervised = Supervised {
            child,
            reaped: false,
            job,
        };
        if !resume(supervised.pid()) {
            supervised.kill_tree();
            return Err(ReadError::spawn("resume"));
        }
        Ok(supervised)
    }
}
