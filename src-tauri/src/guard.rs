//! Recording safety: keep the PC awake and check free disk space.

use std::path::Path;

/// Keeps the computer from sleeping while alive. On Windows the flag is per-thread, so create it
/// on the thread that lives for the whole recording (the session worker). On macOS it runs the
/// system's own `caffeinate -i -w <our pid>`, which also ends by itself if SchoolScribe quits.
pub struct KeepAwake {
    #[cfg(target_os = "macos")]
    child: Option<std::process::Child>,
}

impl KeepAwake {
    pub fn new() -> Self {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::Power::{
                ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
            };
            SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
        }
        #[cfg(target_os = "macos")]
        let awake = KeepAwake {
            child: std::process::Command::new("/usr/bin/caffeinate")
                .args(["-i", "-w", &std::process::id().to_string()])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .map_err(|e| log::warn!("could not keep the Mac awake: {e}"))
                .ok(),
        };
        #[cfg(not(target_os = "macos"))]
        let awake = KeepAwake {};
        awake
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::Power::{ES_CONTINUOUS, SetThreadExecutionState};
            SetThreadExecutionState(ES_CONTINUOUS);
        }
        #[cfg(target_os = "macos")]
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// Free bytes available to the user on the volume containing `dir` (None if unknown).
pub fn free_bytes(dir: &Path) -> Option<u64> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
        let mut probe = dir;
        // Walk up to an existing folder (the recordings folder may not exist yet).
        while !probe.exists() {
            probe = probe.parent()?;
        }
        let wide: Vec<u16> = probe.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut free: u64 = 0;
        let ok = unsafe {
            GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut())
        };
        if ok != 0 { Some(free) } else { None }
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        let mut probe = dir;
        while !probe.exists() {
            probe = probe.parent()?;
        }
        let c = std::ffi::CString::new(probe.as_os_str().as_bytes()).ok()?;
        let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(c.as_ptr(), &mut st) } == 0 {
            Some(st.f_bavail as u64 * st.f_frsize as u64)
        } else {
            None
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = dir;
        None
    }
}

/// Physical memory currently available (None if unknown).
pub fn free_ram_bytes() -> Option<u64> {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m) != 0 { Some(m.ullAvailPhys) } else { None }
    }
    #[cfg(not(windows))]
    None
}

/// While alive, the whole app runs at below-normal priority so Teams/Zoom and the rest of the
/// laptop always win (used during summaries; llama.cpp's own threads inherit the process class).
pub struct BackgroundPriority;

impl BackgroundPriority {
    pub fn new() -> Self {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::Threading::{
                BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, SetPriorityClass,
            };
            SetPriorityClass(GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS);
        }
        BackgroundPriority
    }
}

impl Drop for BackgroundPriority {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::Threading::{
                GetCurrentProcess, NORMAL_PRIORITY_CLASS, SetPriorityClass,
            };
            SetPriorityClass(GetCurrentProcess(), NORMAL_PRIORITY_CLASS);
        }
    }
}

/// Free RAM needed before loading the summary model. The 5 GB file is memory-mapped, so Windows can page
/// parts of it; measured on 9 Dec 2026, the model's own memory peaked at 3.1 GB and the laptop then slowed
/// down. Below this the summary would take far longer and the laptop would stall.
pub const MIN_FREE_RAM_FOR_SUMMARY: u64 = 3_500_000_000;

pub const MIN_FREE_TO_START: u64 = 500 * 1024 * 1024;
pub const LOW_DISK_WARNING: u64 = 200 * 1024 * 1024;

/// Detects "the other side of the call is talking but your mic hears nothing".
#[derive(Default)]
pub struct MicSilenceWatch {
    call_ms: u64,
    mic_ms: u64,
    warned: bool,
}

impl MicSilenceWatch {
    const CALL_RMS: f32 = 0.01;
    const MIC_RMS: f32 = 0.003;
    const WINDOW_MS: u64 = 45_000;

    /// Feed one chunk's loudness; returns true exactly once when the warning should fire.
    pub fn update(&mut self, mic_rms: f32, system_rms: f32, chunk_ms: u64) -> bool {
        if self.warned {
            return false;
        }
        if system_rms > Self::CALL_RMS {
            self.call_ms += chunk_ms;
        }
        if mic_rms > Self::MIC_RMS {
            self.mic_ms += chunk_ms;
        }
        if self.call_ms >= Self::WINDOW_MS {
            if self.mic_ms < 1_000 {
                self.warned = true;
                return true;
            }
            // Mic is fine during this window; start a new one.
            self.call_ms = 0;
            self.mic_ms = 0;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warns_once_when_mic_silent_during_call() {
        let mut w = MicSilenceWatch::default();
        let mut fired = 0;
        for _ in 0..1000 {
            if w.update(0.0, 0.2, 100) {
                fired += 1;
            }
        }
        assert_eq!(fired, 1);
    }

    #[test]
    fn no_warning_when_mic_active() {
        let mut w = MicSilenceWatch::default();
        for i in 0..2000 {
            let mic = if i % 10 == 0 { 0.05 } else { 0.0 };
            assert!(!w.update(mic, 0.2, 100));
        }
    }

    #[test]
    fn no_warning_without_call_audio() {
        let mut w = MicSilenceWatch::default();
        for _ in 0..2000 {
            assert!(!w.update(0.0, 0.0, 100));
        }
    }

    #[test]
    fn free_bytes_reports_something_for_temp() {
        if cfg!(windows) {
            assert!(free_bytes(&std::env::temp_dir().join("does-not-exist-yet")).unwrap_or(0) > 0);
        }
    }
}
