//! Windows: who has an active capture session, via the documented Core Audio session API.
//! No registry, no window titles, no app-name list.

use std::collections::HashMap;

use windows::Win32::Foundation::{CloseHandle, S_OK};
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    MMDeviceEnumerator, eCapture,
};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{HSTRING, Interface, PCWSTR, PWSTR};

use crate::{MicActivitySource, MicUser, Scan, label_from_path};

pub struct WasapiSessions {
    com_ready: bool,
    own_pid: u32,
    /// pid → label, so the exe's version info isn't read every 3 s.
    labels: HashMap<u32, String>,
}

impl WasapiSessions {
    pub fn new() -> Self {
        Self { com_ready: false, own_pid: std::process::id(), labels: HashMap::new() }
    }
}

impl MicActivitySource for WasapiSessions {
    fn scan(&mut self) -> Scan {
        if !self.com_ready {
            // S_FALSE (already initialised on this thread) is fine too; RPC_E_CHANGED_MODE is not.
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if hr.is_err() {
                return Scan::Unknown(format!("COM could not start ({hr:?})"));
            }
            self.com_ready = true;
        }
        let (users, problems) = unsafe { scan_once(self.own_pid) };
        let users: Vec<MicUser> = users
            .into_iter()
            .map(|pid| {
                let app = self.labels.entry(pid).or_insert_with(|| process_label(pid)).clone();
                MicUser { pid, app }
            })
            .collect();
        if self.labels.len() > 256 {
            self.labels.clear();
        }
        if !users.is_empty() {
            Scan::Active(users)
        } else if let Some(p) = problems.first() {
            Scan::Unknown(p.clone())
        } else {
            Scan::Idle
        }
    }
}

/// Returns (pids with an active capture session, problems). Any problem means the scan is partial.
unsafe fn scan_once(own_pid: u32) -> (Vec<u32>, Vec<String>) {
    let mut pids: Vec<u32> = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    // A fresh enumerator and fresh session managers every scan: no stale snapshots.
    let enumerator: IMMDeviceEnumerator = match unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
        Ok(e) => e,
        Err(e) => return (pids, vec![format!("device enumerator: {e}")]),
    };
    let devices = match unsafe { enumerator.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) } {
        Ok(d) => d,
        Err(e) => return (pids, vec![format!("capture devices: {e}")]),
    };
    let count = match unsafe { devices.GetCount() } {
        Ok(n) => n,
        Err(e) => return (pids, vec![format!("capture device count: {e}")]),
    };
    for i in 0..count {
        let device = match unsafe { devices.Item(i) } {
            Ok(d) => d,
            Err(e) => {
                problems.push(format!("capture device {i}: {e}"));
                continue;
            }
        };
        let manager: IAudioSessionManager2 = match unsafe { device.Activate(CLSCTX_ALL, None) } {
            Ok(m) => m,
            Err(e) => {
                problems.push(format!("session manager {i}: {e}"));
                continue;
            }
        };
        let sessions = match unsafe { manager.GetSessionEnumerator() } {
            Ok(s) => s,
            Err(e) => {
                problems.push(format!("sessions {i}: {e}"));
                continue;
            }
        };
        let n = match unsafe { sessions.GetCount() } {
            Ok(n) => n,
            Err(e) => {
                problems.push(format!("session count {i}: {e}"));
                continue;
            }
        };
        for j in 0..n {
            let control = match unsafe { sessions.GetSession(j) }.and_then(|c| c.cast::<IAudioSessionControl2>()) {
                Ok(c) => c,
                Err(e) => {
                    problems.push(format!("session {i}/{j}: {e}"));
                    continue;
                }
            };
            if unsafe { control.IsSystemSoundsSession() } == S_OK {
                continue;
            }
            match unsafe { control.GetState() } {
                Ok(s) if s == AudioSessionStateActive => {}
                Ok(_) => continue,
                Err(e) => {
                    problems.push(format!("session state {i}/{j}: {e}"));
                    continue;
                }
            }
            // AUDCLNT_S_NO_SINGLE_PROCESS is a success code: the pid is then the session's first
            // process. Good enough for a label; it can't make us skip a real user.
            match unsafe { control.GetProcessId() } {
                Ok(pid) if pid != 0 && pid != own_pid => {
                    if !pids.contains(&pid) {
                        pids.push(pid);
                    }
                }
                Ok(_) => {}
                Err(e) => problems.push(format!("session process {i}/{j}: {e}")),
            }
        }
    }
    (pids, problems)
}

/// "Microsoft Teams" from the exe's version resource, else the exe name, else "Another app".
fn process_label(pid: u32) -> String {
    let Some(path) = process_path(pid) else { return "Another app".to_string() };
    file_description(&path).unwrap_or_else(|| label_from_path(&path))
}

fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        r.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn file_description(path: &str) -> Option<String> {
    unsafe {
        let file = HSTRING::from(path);
        let size = GetFileVersionInfoSizeW(&file, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&file, None, size, data.as_mut_ptr().cast()).ok()?;
        // First language/code page pair.
        let mut ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut len = 0u32;
        let tr = HSTRING::from(r"\VarFileInfo\Translation");
        if !VerQueryValueW(data.as_ptr().cast(), PCWSTR(tr.as_ptr()), &mut ptr, &mut len).as_bool() || len < 4 || ptr.is_null() {
            return None;
        }
        let pair = std::slice::from_raw_parts(ptr as *const u16, 2);
        let key = HSTRING::from(format!(r"\StringFileInfo\{:04x}{:04x}\FileDescription", pair[0], pair[1]));
        let mut sp: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut slen = 0u32;
        if !VerQueryValueW(data.as_ptr().cast(), PCWSTR(key.as_ptr()), &mut sp, &mut slen).as_bool() || slen == 0 || sp.is_null() {
            return None;
        }
        let chars = std::slice::from_raw_parts(sp as *const u16, slen as usize);
        let s = String::from_utf16_lossy(chars).trim_end_matches('\0').trim().to_string();
        let s: String = s.chars().filter(|c| !c.is_control()).take(60).collect();
        if s.is_empty() { None } else { Some(s) }
    }
}
