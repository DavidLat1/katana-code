//! Child processes (Claude CLI, Codex, Antigravity, tool commands) live in a Windows job object
//! with KILL_ON_JOB_CLOSE: when Katana exits, even after a crash, Windows ends them together with
//! everything they started (MCP servers, language servers, shells).

#[cfg(windows)]
mod imp {
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    /// The job handle stays open for the lifetime of the app; Windows closes it on exit.
    fn job() -> Option<HANDLE> {
        static JOB: OnceLock<usize> = OnceLock::new();
        let h = *JOB.get_or_init(|| unsafe {
            let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if h.is_null() { return 0; }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(h, JobObjectExtendedLimitInformation, &info as *const _ as *const core::ffi::c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32);
            h as usize
        });
        (h != 0).then_some(h as HANDLE)
    }

    pub fn adopt(raw: std::os::windows::io::RawHandle) {
        if let Some(j) = job() { unsafe { AssignProcessToJobObject(j, raw as HANDLE); } }
    }
}

/// Puts a freshly started child process into the job (no-op outside Windows).
#[cfg(windows)]
pub fn adopt_std(child: &std::process::Child) {
    use std::os::windows::io::AsRawHandle;
    imp::adopt(child.as_raw_handle());
}

#[cfg(windows)]
pub fn adopt_tokio(child: &tokio::process::Child) {
    if let Some(h) = child.raw_handle() { imp::adopt(h); }
}

#[cfg(not(windows))]
pub fn adopt_std(_child: &std::process::Child) {}
#[cfg(not(windows))]
pub fn adopt_tokio(_child: &tokio::process::Child) {}

#[cfg(all(test, windows))]
mod tests {
    /// Startet cmd, das selbst ein langes ping startet, und schreibt die PID. Nach Testende muss alles beendet sein.
    #[test]
    #[ignore]
    fn job_spawn_for_manual_check() {
        let ch = std::process::Command::new("cmd").args(["/C", "ping -n 60 127.0.0.1 >NUL"]).spawn().unwrap();
        super::adopt_std(&ch);
        std::fs::write(std::env::temp_dir().join("katana_job_pid.txt"), ch.id().to_string()).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
}

// change 001 - Kindprozesse in einem Windows-Job-Objekt: beim Beenden der App endet alles mit
