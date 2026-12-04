use std::{io, time::Duration};

use tokio::process::{Child, Command};

pub(crate) struct ManagedProcessTree(platform::ManagedProcessTree);

impl ManagedProcessTree {
    pub(crate) fn attach(child: &mut Child) -> io::Result<Self> {
        platform::ManagedProcessTree::attach(child).map(Self)
    }

    pub(crate) async fn terminate(
        &self,
        child: &mut Child,
        timeout: Duration,
    ) -> io::Result<std::process::ExitStatus> {
        self.0.terminate(child, timeout).await
    }

    pub(crate) async fn cleanup_after_exit(&self) -> io::Result<()> {
        self.0.cleanup_after_exit().await
    }
}

pub(crate) fn configure_command(command: &mut Command) {
    platform::configure_command(command);
}

#[cfg(unix)]
mod platform {
    use std::{io, os::unix::process::CommandExt, time::Duration};

    use tokio::{
        process::{Child, Command},
        sync::Mutex,
        time::{Instant, sleep},
    };

    pub(super) struct ManagedProcessTree {
        process_group_id: libc::pid_t,
        terminated: Mutex<bool>,
    }

    impl ManagedProcessTree {
        pub(super) fn attach(child: &mut Child) -> io::Result<Self> {
            let process_id = child.id().ok_or_else(|| {
                io::Error::other("Native process exited before process group could be recorded")
            })?;
            let process_group_id = libc::pid_t::try_from(process_id)
                .map_err(|_| io::Error::other("Native process ID exceeds platform range"))?;
            Ok(Self {
                process_group_id,
                terminated: Mutex::new(false),
            })
        }

        pub(super) async fn terminate(
            &self,
            child: &mut Child,
            timeout: Duration,
        ) -> io::Result<std::process::ExitStatus> {
            let deadline = Instant::now() + timeout;
            self.terminate_group(timeout).await?;
            tokio::time::timeout_at(deadline, child.wait())
                .await
                .map_err(|_| {
                    io::Error::new(
                        io::ErrorKind::TimedOut,
                        "Timed out waiting for managed process tree",
                    )
                })?
        }

        pub(super) async fn cleanup_after_exit(&self) -> io::Result<()> {
            self.terminate_group(Duration::from_millis(250)).await
        }

        async fn terminate_group(&self, timeout: Duration) -> io::Result<()> {
            let mut terminated = self.terminated.lock().await;
            if *terminated {
                return Ok(());
            }
            signal_group(self.process_group_id, libc::SIGTERM)?;
            let deadline = Instant::now() + timeout;
            let grace_deadline = Instant::now() + (timeout / 2).min(Duration::from_millis(250));
            while Instant::now() < grace_deadline {
                if !group_exists(self.process_group_id)? {
                    *terminated = true;
                    return Ok(());
                }
                sleep(Duration::from_millis(10).min(grace_deadline - Instant::now())).await;
            }
            if group_exists(self.process_group_id)? {
                signal_group(self.process_group_id, libc::SIGKILL)?;
            }
            *terminated = true;
            if Instant::now() > deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Timed out cleaning up managed process group",
                ));
            }
            Ok(())
        }
    }

    impl Drop for ManagedProcessTree {
        fn drop(&mut self) {
            if !*self.terminated.get_mut() {
                let _ = signal_group(self.process_group_id, libc::SIGKILL);
            }
        }
    }

    pub(super) fn configure_command(command: &mut Command) {
        // shortcut: POSIX descendants can escape with setsid or setpgid; use cgroups for strict containment.
        command.as_std_mut().process_group(0);
    }

    fn signal_group(process_group_id: libc::pid_t, signal: libc::c_int) -> io::Result<()> {
        if unsafe { libc::killpg(process_group_id, signal) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) {
            Ok(())
        } else {
            Err(error)
        }
    }

    fn group_exists(process_group_id: libc::pid_t) -> io::Result<bool> {
        if unsafe { libc::killpg(process_group_id, 0) } == 0 {
            return Ok(true);
        }
        let error = io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::ESRCH) => Ok(false),
            Some(libc::EPERM) => Ok(true),
            _ => Err(error),
        }
    }
}

#[cfg(windows)]
mod platform {
    use std::{
        io,
        mem::size_of,
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        ptr::{null, null_mut},
        time::Duration,
    };

    use tokio::{
        process::{Child, Command},
        time::{Instant, sleep},
    };
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        System::{
            Console::{CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent},
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First,
                Thread32Next,
            },
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
                JobObjectBasicAccountingInformation, JobObjectExtendedLimitInformation,
                QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
            },
            Threading::{
                CREATE_NEW_PROCESS_GROUP, CREATE_SUSPENDED, OpenProcess, OpenThread,
                PROCESS_SET_QUOTA, PROCESS_TERMINATE, ResumeThread, THREAD_SUSPEND_RESUME,
            },
        },
    };

    pub(super) struct ManagedProcessTree {
        job: OwnedHandle,
        process_group_id: u32,
    }

    impl ManagedProcessTree {
        pub(super) fn attach(child: &mut Child) -> io::Result<Self> {
            let process_group_id = child
                .id()
                .ok_or_else(|| io::Error::other("Native process exited before job assignment"))?;
            let raw_job = unsafe { CreateJobObjectW(null(), null()) };
            if raw_job.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = unsafe { OwnedHandle::from_raw_handle(raw_job.cast()) };
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if unsafe {
                SetInformationJobObject(
                    job.as_raw_handle().cast(),
                    JobObjectExtendedLimitInformation,
                    (&mut limits as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            let process =
                unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, process_group_id) };
            if process.is_null() {
                return Err(io::Error::last_os_error());
            }
            let process = unsafe { OwnedHandle::from_raw_handle(process.cast()) };
            if unsafe {
                AssignProcessToJobObject(job.as_raw_handle().cast(), process.as_raw_handle().cast())
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            resume_primary_thread(process_group_id)?;
            Ok(Self {
                job,
                process_group_id,
            })
        }

        pub(super) async fn terminate(
            &self,
            child: &mut Child,
            timeout: Duration,
        ) -> io::Result<std::process::ExitStatus> {
            let deadline = Instant::now() + timeout;
            if child.try_wait()?.is_none()
                && self.active_processes()? > 0
                && self.request_graceful_stop()
            {
                sleep((timeout / 2).min(Duration::from_millis(250))).await;
            }
            self.terminate_job()?;
            if child.try_wait()?.is_some() {
                return child.wait().await;
            }
            tokio::time::timeout_at(deadline, child.wait())
                .await
                .map_err(|_| {
                    io::Error::new(
                        io::ErrorKind::TimedOut,
                        "Timed out waiting for managed process job",
                    )
                })?
        }

        pub(super) async fn cleanup_after_exit(&self) -> io::Result<()> {
            self.terminate_job()
        }

        fn request_graceful_stop(&self) -> bool {
            unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, self.process_group_id) != 0 }
        }

        fn active_processes(&self) -> io::Result<u32> {
            let mut accounting = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
            if unsafe {
                QueryInformationJobObject(
                    self.job.as_raw_handle().cast(),
                    JobObjectBasicAccountingInformation,
                    (&mut accounting as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                    size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                    null_mut(),
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(accounting.ActiveProcesses)
        }

        fn terminate_job(&self) -> io::Result<()> {
            if self.active_processes()? == 0 {
                return Ok(());
            }
            if unsafe { TerminateJobObject(self.job.as_raw_handle().cast(), 1) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }
    }

    pub(super) fn configure_command(command: &mut Command) {
        command.creation_flags(CREATE_SUSPENDED | CREATE_NEW_PROCESS_GROUP);
    }

    fn resume_primary_thread(process_id: u32) -> io::Result<()> {
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
        if snapshot == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot.cast()) };
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut thread_id = None;
        let mut found = unsafe { Thread32First(snapshot.as_raw_handle().cast(), &mut entry) } != 0;
        while found {
            if entry.th32OwnerProcessID == process_id {
                thread_id = Some(entry.th32ThreadID);
                break;
            }
            found = unsafe { Thread32Next(snapshot.as_raw_handle().cast(), &mut entry) } != 0;
        }
        let thread_id = thread_id.ok_or_else(|| {
            io::Error::other("Could not find suspended native process primary thread")
        })?;
        let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, thread_id) };
        if thread.is_null() {
            return Err(io::Error::last_os_error());
        }
        let thread = unsafe { OwnedHandle::from_raw_handle(thread.cast()) };
        let previous_suspend_count = unsafe { ResumeThread(thread.as_raw_handle().cast()) };
        if previous_suspend_count == u32::MAX {
            return Err(io::Error::last_os_error());
        }
        if previous_suspend_count != 1 {
            return Err(io::Error::other(
                "Unexpected suspend count for native process primary thread",
            ));
        }
        Ok(())
    }
}
