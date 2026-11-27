//! Recording safety: keep the PC awake and check free disk space.

use std::path::Path;

/// Keeps Windows from sleeping while alive. The flag is per-thread, so create it on the thread
/// that lives for the whole recording (the session worker).
pub struct KeepAwake;

impl KeepAwake {
    pub fn new() -> Self {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::Power::{
                ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
            };
            SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
        }
        KeepAwake
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::Power::{ES_CONTINUOUS, SetThreadExecutionState};
            SetThreadExecutionState(ES_CONTINUOUS);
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
    #[cfg(not(windows))]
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

/// Free RAM needed before loading the summary model (the 3 GB file is memory-mapped, so Windows
/// can page parts of it; this leaves room for the context and the rest of the laptop).
pub const MIN_FREE_RAM_FOR_SUMMARY: u64 = 3 * 1024 * 1024 * 1024;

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
