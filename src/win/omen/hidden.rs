//! OMEN on a desktop of its own. Windows never shows that desktop, so the app
//! cannot appear on screen, in the taskbar or take the keyboard from the game.
use super::Hub;
use crate::win::sys::{wide, Handle};
use std::{
    mem::{size_of, zeroed},
    path::PathBuf,
    ptr::null,
};
use windows_sys::Win32::{
    Foundation::GENERIC_ALL,
    System::{JobObjects::*, StationsAndDesktops::*, Threading::*},
};

const NAME: &str = "VictusPointerGuard_OMEN";

pub(super) struct Hidden {
    process: Handle,
    // OMEN allows one instance. Closing this handle ends the hidden one, even
    // when the worker is killed, so it can never block the user's own OMEN.
    _job: Handle,
}

impl Hidden {
    /// Move this thread to the hidden desktop and start OMEN there. The caller
    /// checks first that OMEN is not open. None leaves the thread where it was.
    pub fn open() -> Option<Self> {
        // The command HP registers for the app, resolved by Windows to its package.
        let exe = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\WindowsApps\ogh.exe");
        let mut command = wide(&format!("\"{}\" {}", exe.display(), super::hub::PAGE));
        let mut name = wide(NAME);
        unsafe {
            let job = Handle::new(CreateJobObjectW(null(), null()))?;
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
            // HP's background programs, if OMEN starts any, stay out of the job.
            limits.BasicLimitInformation.LimitFlags =
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
            let size = size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
            let set = SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, &limits as *const _ as _, size);
            if set == 0 {
                return None;
            }
            let before = GetThreadDesktop(GetCurrentThreadId());
            // Never closed: the worker exits right after its one task.
            let desktop = CreateDesktopW(name.as_ptr(), null(), null(), 0, GENERIC_ALL, null());
            if desktop.is_null() || SetThreadDesktop(desktop) == 0 {
                return None;
            }
            let mut start: STARTUPINFOW = zeroed();
            start.cb = size_of::<STARTUPINFOW>() as u32;
            start.lpDesktop = name.as_mut_ptr();
            let mut info: PROCESS_INFORMATION = zeroed();
            let created = CreateProcessW(
                null(),
                command.as_mut_ptr(),
                null(),
                null(),
                0,
                CREATE_SUSPENDED,
                null(),
                null(),
                &start,
                &mut info,
            );
            if created == 0 {
                SetThreadDesktop(before);
                return None;
            }
            let (process, thread) = (Handle::new(info.hProcess)?, Handle::new(info.hThread)?);
            if AssignProcessToJobObject(job.0, process.0) == 0 {
                TerminateProcess(process.0, 1);
                SetThreadDesktop(before);
                return None;
            }
            ResumeThread(thread.0);
            Some(Self { process, _job: job })
        }
    }
}
impl Drop for Hidden {
    /// Let OMEN close by itself. HP keeps the mode and the fans without it.
    fn drop(&mut self) {
        if let Some(hub) = Hub::find() {
            hub.close();
            unsafe {
                WaitForSingleObject(self.process.0, 6000);
            }
        }
    }
}
