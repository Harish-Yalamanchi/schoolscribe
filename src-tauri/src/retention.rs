//! Automatic deletion: every meeting is deleted 21 days after it was recorded (database rows and its
//! audio file), at start-up and every hour. Manual deletes use the same file purge.
//!
//! Safety rules (owner requirement):
//! - Only the exact file the app created is deleted: `<recordings folder>\<name>.wav`, nothing deeper,
//!   no folders, never recursive.
//! - Never follow symlinks or junctions: the file is opened without following a reparse point, checked
//!   through that same handle (not a reparse point, not a folder, its real path is exactly inside the
//!   recordings folder) and deleted through that handle, so it can't be swapped in between.
//! - Crash-safe: the path is queued in the database in the same transaction that deletes the row
//!   (`sa_store::Store::delete_meeting`); the queue is retried until the file is gone.
//! - A failed database query stops the round (it is never read as "no meetings").
//! - Locked files stay queued and are retried; problems are shown in Settings.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::{DateTime, Local};
use sa_store::{Meeting, Store};

pub const RETENTION_DAYS: i64 = 21;

/// One purge at a time (start-up, hourly and manual deletes may overlap).
static PURGE: Mutex<()> = Mutex::new(());

/// The real (resolved) location of each recordings folder, fixed the first time it is seen to be a
/// plain folder. Later checks compare against this, so if the folder is swapped for a junction
/// afterwards, files behind the junction no longer match and are refused.
static REAL_DIR: Mutex<Option<HashMap<PathBuf, PathBuf>>> = Mutex::new(None);

fn real_dir(recordings_dir: &Path) -> Result<PathBuf, String> {
    match std::fs::symlink_metadata(recordings_dir) {
        Ok(m) if is_link_like(&m) => return Err("the recordings folder is a link; not following it".into()),
        Ok(m) if !m.is_dir() => return Err("the recordings folder is not a folder".into()),
        Ok(_) => {}
        // The folder was there when the recording was made. If it is missing now (renamed, a
        // disconnected drive) the file may come back: keep it queued instead of forgetting it.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err("the recordings folder is missing; will try again when it is back".into());
        }
        Err(e) => return Err(format!("can't read the recordings folder: {e}")),
    }
    let mut cache = REAL_DIR.lock().unwrap_or_else(|e| e.into_inner());
    let cache = cache.get_or_insert_with(HashMap::new);
    if let Some(d) = cache.get(recordings_dir) {
        return Ok(d.clone());
    }
    let d = std::fs::canonicalize(recordings_dir).map_err(|e| format!("can't resolve the recordings folder: {e}"))?;
    cache.insert(recordings_dir.to_path_buf(), d.clone());
    Ok(d)
}

/// The moment a meeting becomes due for deletion: 21 days after it started. A meeting whose start
/// time can't be read is due straight away (fail safe: it must not be kept forever).
pub fn delete_after(m: &Meeting) -> Option<DateTime<Local>> {
    DateTime::parse_from_rfc3339(&m.started_at)
        .ok()
        .map(|t| t.with_timezone(&Local) + chrono::Duration::days(RETENTION_DAYS))
}

pub fn is_due(m: &Meeting, now: DateTime<Local>, active_id: Option<&str>) -> bool {
    if m.status == "recording" || active_id == Some(m.id.as_str()) {
        return false;
    }
    match delete_after(m) {
        Some(due) => now >= due,
        None => true,
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct PurgeReport {
    pub deleted: usize,
    /// Still queued (locked, refused or failed); shown in Settings.
    pub remaining: usize,
}

/// Deletes every meeting that is due, then purges the file queue.
/// Errors (e.g. the database can't be read) abort the round; nothing is assumed.
pub fn run(store: &Store, recordings_dir: &Path, active_id: Option<&str>) -> anyhow::Result<(usize, PurgeReport)> {
    let now = Local::now();
    let meetings = store.list_meetings()?; // an error here stops the round
    let mut removed = 0;
    for m in meetings.iter().filter(|m| is_due(m, now, active_id)) {
        store.delete_meeting(&m.id)?;
        removed += 1;
    }
    let report = purge(store, recordings_dir)?;
    if removed > 0 || report.deleted > 0 {
        log::info!("retention: {removed} meeting(s) older than {RETENTION_DAYS} days deleted, {} file(s) removed", report.deleted);
        store.checkpoint();
    }
    Ok((removed, report))
}

/// True while `path` is still queued (not yet deleted).
pub fn still_pending(store: &Store, path: &str) -> anyhow::Result<bool> {
    Ok(!path.is_empty() && store.pending_deletions()?.iter().any(|p| p.path == path))
}

/// Tries to delete every queued file.
pub fn purge(store: &Store, recordings_dir: &Path) -> anyhow::Result<PurgeReport> {
    let _one = PURGE.lock().unwrap_or_else(|e| e.into_inner());
    let mut report = PurgeReport::default();
    for p in store.pending_deletions()? {
        match remove_recording(recordings_dir, Path::new(&p.path)) {
            Ok(()) => {
                store.deletion_done(&p.path)?;
                report.deleted += 1;
            }
            Err(e) => {
                if p.attempts == 0 || p.last_error.as_deref() != Some(e.as_str()) {
                    log::warn!("could not delete a recording yet ({e}); will retry");
                }
                store.deletion_failed(&p.path, &e)?;
                report.remaining += 1;
            }
        }
    }
    Ok(report)
}

/// Deletes one recording created by the app. Ok(()) also when the file is already gone.
/// Err(reason) keeps it queued.
pub fn remove_recording(recordings_dir: &Path, path: &Path) -> Result<(), String> {
    let name = check_shape(recordings_dir, path)?;
    platform::delete_exact(&real_dir(recordings_dir)?.join(name))
}

/// The stored path must be exactly `<recordings_dir>\<file>.wav` (compared as written, before any
/// link is resolved). Returns the file name.
pub(crate) fn check_shape<'a>(recordings_dir: &Path, path: &'a Path) -> Result<&'a std::ffi::OsStr, String> {
    let name = path.file_name().ok_or("no file name")?;
    if path.parent() != Some(recordings_dir) {
        return Err("not directly inside the recordings folder; not deleting it".into());
    }
    let is_wav = Path::new(name).extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("wav"));
    if !is_wav {
        return Err("not a .wav recording; not deleting it".into());
    }
    Ok(name)
}

pub(crate) fn is_link_like(m: &std::fs::Metadata) -> bool {
    if m.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

#[cfg(windows)]
mod platform {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SHARING_VIOLATION, GetLastError, HANDLE,
        INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, CreateFileW, DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_NAME_NORMALIZED,
        FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileDispositionInfo,
        GetFileInformationByHandle, GetFinalPathNameByHandleW, OPEN_EXISTING, SetFileInformationByHandle,
        VOLUME_NAME_DOS,
    };

    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    fn wide(p: &Path) -> Vec<u16> {
        p.as_os_str().encode_wide().chain(Some(0)).collect()
    }

    /// Strips the `\\?\` prefix and lower-cases, for comparing two Windows paths.
    fn norm(s: &str) -> String {
        s.strip_prefix(r"\\?\").unwrap_or(s).to_lowercase()
    }

    /// `expected` is the canonical recordings folder joined with the file name.
    pub fn delete_exact(expected: &Path) -> Result<(), String> {
        let path = wide(expected);
        // Documented flags: OPEN_REPARSE_POINT opens a link itself instead of its target;
        // BACKUP_SEMANTICS lets a folder be opened so we can see it is one (and refuse it).
        let h = unsafe {
            CreateFileW(
                path.as_ptr(),
                DELETE | FILE_READ_ATTRIBUTES,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS,
                std::ptr::null_mut(),
            )
        };
        if h == INVALID_HANDLE_VALUE {
            let e = unsafe { GetLastError() };
            return match e {
                ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(()),
                ERROR_SHARING_VIOLATION => Err("the file is open in another program".into()),
                _ => Err(format!("can't open the file (Windows error {e})")),
            };
        }
        let h = Handle(h);

        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        if unsafe { GetFileInformationByHandle(h.0, &mut info) } == 0 {
            return Err(format!("can't read the file's attributes (Windows error {})", unsafe { GetLastError() }));
        }
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err("the recording is a link; not following it".into());
        }
        if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
            return Err("that is a folder, not a recording; not deleting it".into());
        }

        let mut buf = vec![0u16; 1024];
        let n = unsafe { GetFinalPathNameByHandleW(h.0, buf.as_mut_ptr(), buf.len() as u32, FILE_NAME_NORMALIZED | VOLUME_NAME_DOS) };
        if n == 0 || n as usize >= buf.len() {
            return Err(format!("can't check where the file really is (Windows error {})", unsafe { GetLastError() }));
        }
        let real = String::from_utf16_lossy(&buf[..n as usize]);
        if norm(&real) != norm(&expected.to_string_lossy()) {
            return Err("the file is not really inside the recordings folder; not deleting it".into());
        }

        let disp = FILE_DISPOSITION_INFO { DeleteFile: true };
        let ok = unsafe {
            SetFileInformationByHandle(
                h.0,
                FileDispositionInfo,
                &disp as *const _ as *const core::ffi::c_void,
                std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
            )
        };
        if ok == 0 {
            return Err(format!("Windows refused to delete the file (error {})", unsafe { GetLastError() }));
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod platform {
    use std::path::Path;

    /// macOS/Linux: no-follow check then unlink (unlink never follows the last component).
    pub fn delete_exact(expected: &Path) -> Result<(), String> {
        match std::fs::symlink_metadata(expected) {
            Ok(m) if m.file_type().is_symlink() => Err("the recording is a link; not following it".into()),
            Ok(m) if !m.is_file() => Err("that is not a regular file; not deleting it".into()),
            Ok(_) => match std::fs::remove_file(expected) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(format!("can't delete the file: {e}")),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("can't read the file: {e}")),
        }
    }
}

/// The recordings folder as stored in meeting rows.
pub fn recordings_dir() -> PathBuf {
    // Not Documents/Music/Desktop: Defender Controlled Folder Access blocks unknown apps there.
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    home.join("summaryai-recordings")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meeting(started: &str, status: &str) -> Meeting {
        Meeting {
            id: "m".into(),
            title: "t".into(),
            started_at: started.into(),
            ended_at: None,
            duration_ms: None,
            audio_path: String::new(),
            status: status.into(),
            template: None,
        }
    }

    #[test]
    fn due_after_21_days_never_while_recording() {
        let now = Local::now();
        let old = (now - chrono::Duration::days(21) - chrono::Duration::minutes(1)).to_rfc3339();
        let young = (now - chrono::Duration::days(20)).to_rfc3339();
        assert!(is_due(&meeting(&old, "done"), now, None));
        assert!(is_due(&meeting(&old, "interrupted"), now, None));
        assert!(!is_due(&meeting(&young, "done"), now, None));
        assert!(!is_due(&meeting(&old, "recording"), now, None));
        assert!(!is_due(&meeting(&old, "done"), now, Some("m")));
        // Unreadable date: fail safe, delete.
        assert!(is_due(&meeting("garbage", "done"), now, None));
        // Future date (clock moved): kept.
        assert!(!is_due(&meeting(&(now + chrono::Duration::days(3)).to_rfc3339(), "done"), now, None));
    }

    #[test]
    fn deletes_only_exact_wav_inside_the_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let rec = tmp.path().join("rec");
        std::fs::create_dir_all(rec.join("sub")).unwrap();
        let ok = rec.join("a.wav");
        std::fs::write(&ok, b"x").unwrap();
        let deeper = rec.join("sub").join("b.wav");
        std::fs::write(&deeper, b"x").unwrap();
        let txt = rec.join("c.txt");
        std::fs::write(&txt, b"x").unwrap();
        let outside = tmp.path().join("d.wav");
        std::fs::write(&outside, b"x").unwrap();

        assert_eq!(remove_recording(&rec, &ok), Ok(()));
        assert!(!ok.exists());
        assert_eq!(remove_recording(&rec, &ok), Ok(()), "already gone counts as done");
        assert!(remove_recording(&rec, &deeper).is_err());
        assert!(remove_recording(&rec, &txt).is_err());
        assert!(remove_recording(&rec, &outside).is_err());
        assert!(remove_recording(&rec, &rec.join("..").join("d.wav")).is_err());
        assert!(deeper.exists() && txt.exists() && outside.exists());
        // A folder named like a recording is never deleted.
        let fake = rec.join("e.wav");
        std::fs::create_dir(&fake).unwrap();
        assert!(remove_recording(&rec, &fake).is_err());
        assert!(fake.is_dir());
    }

    #[cfg(windows)]
    #[test]
    fn never_follows_a_junctioned_folder() {
        // A junction needs no admin rights (unlike a symlink).
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("precious");
        std::fs::create_dir_all(&target).unwrap();
        let victim = target.join("a.wav");
        std::fs::write(&victim, b"x").unwrap();
        let rec = tmp.path().join("rec");
        let st = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&rec)
            .arg(&target)
            .output()
            .unwrap();
        assert!(st.status.success(), "{st:?}");
        assert!(remove_recording(&rec, &rec.join("a.wav")).is_err());
        assert!(victim.exists(), "file behind a junction must survive");
    }

    #[cfg(windows)]
    #[test]
    fn locked_file_stays_queued() {
        use std::os::windows::fs::OpenOptionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let rec = tmp.path().join("rec");
        std::fs::create_dir_all(&rec).unwrap();
        let f = rec.join("a.wav");
        std::fs::write(&f, b"x").unwrap();
        // Open without FILE_SHARE_DELETE, like a media player might.
        let held = std::fs::OpenOptions::new().read(true).share_mode(1 /* FILE_SHARE_READ */).open(&f).unwrap();
        let store = Store::open(&tmp.path().join("t.db")).unwrap();
        let m = store.create_meeting("x", &f.to_string_lossy()).unwrap();
        store.delete_meeting(&m.id).unwrap();
        let r = purge(&store, &rec).unwrap();
        assert_eq!(r, PurgeReport { deleted: 0, remaining: 1 });
        assert_eq!(store.pending_deletions().unwrap()[0].attempts, 1);
        drop(held);
        let r = purge(&store, &rec).unwrap();
        assert_eq!(r, PurgeReport { deleted: 1, remaining: 0 });
        assert!(!f.exists());
    }

    #[test]
    fn missing_folder_keeps_the_file_queued() {
        let tmp = tempfile::tempdir().unwrap();
        let rec = tmp.path().join("rec");
        std::fs::create_dir_all(&rec).unwrap();
        let f = rec.join("a.wav");
        std::fs::write(&f, b"x").unwrap();
        let store = Store::open(&tmp.path().join("t.db")).unwrap();
        let m = store.create_meeting("x", &f.to_string_lossy()).unwrap();
        store.delete_meeting(&m.id).unwrap();
        let away = tmp.path().join("rec-renamed");
        std::fs::rename(&rec, &away).unwrap();
        assert_eq!(purge(&store, &rec).unwrap(), PurgeReport { deleted: 0, remaining: 1 });
        std::fs::rename(&away, &rec).unwrap();
        assert_eq!(purge(&store, &rec).unwrap(), PurgeReport { deleted: 1, remaining: 0 });
        assert!(!f.exists());
    }

    #[test]
    fn run_deletes_due_meetings_and_their_files() {
        let tmp = tempfile::tempdir().unwrap();
        let rec = tmp.path().join("rec");
        std::fs::create_dir_all(&rec).unwrap();
        let store = Store::open(&tmp.path().join("t.db")).unwrap();
        let f = rec.join("old.wav");
        std::fs::write(&f, b"x").unwrap();
        let old = store.create_meeting("old", &f.to_string_lossy()).unwrap();
        store.finish_meeting(&old.id, 1).unwrap();
        let g = rec.join("new.wav");
        std::fs::write(&g, b"x").unwrap();
        let young = store.create_meeting("new", &g.to_string_lossy()).unwrap();
        store.finish_meeting(&young.id, 1).unwrap();
        // Nothing due yet.
        assert_eq!(run(&store, &rec, None).unwrap().0, 0);
        assert!(f.exists() && g.exists());
        // Age the first meeting.
        let past = (Local::now() - chrono::Duration::days(22)).to_rfc3339();
        store.debug_set_started_at(&old.id, &past).unwrap();
        let (removed, report) = run(&store, &rec, None).unwrap();
        assert_eq!((removed, report.deleted, report.remaining), (1, 1, 0));
        assert!(!f.exists() && g.exists());
        assert!(store.get_meeting(&old.id).unwrap().is_none());
    }
}
