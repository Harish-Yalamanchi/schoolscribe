//! SchoolScribe storage.
//!
//! CONTRACT (used by the app crate; keep these signatures). `Store` is Send + Sync.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use chrono::{DateTime, Local};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Meeting {
    pub id: String,
    pub title: String,
    /// RFC 3339, local time with offset.
    pub started_at: String,
    pub ended_at: Option<String>,
    pub duration_ms: Option<u64>,
    pub audio_path: String,
    /// "recording" | "done" | "interrupted" (app closed/crashed while recording).
    pub status: String,
    /// Minutes template id (None = default).
    pub template: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SegmentRow {
    pub id: i64,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    /// "You", "Others", "Speaker 2", a renamed speaker, or None (not known).
    pub speaker: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Txt,
    Markdown,
}

pub struct Store {
    conn: Mutex<Connection>,
}

const SCHEMA_VERSION: i64 = 6;

const MEETING_COLS: &str = "id, title, started_at, ended_at, duration_ms, audio_path, status, template";

fn to_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

fn to_u64(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

fn meeting_from_row(row: &Row<'_>) -> rusqlite::Result<Meeting> {
    Ok(Meeting {
        id: row.get(0)?,
        title: row.get(1)?,
        started_at: row.get(2)?,
        ended_at: row.get(3)?,
        duration_ms: row.get::<_, Option<i64>>(4)?.map(to_u64),
        audio_path: row.get(5)?,
        status: row.get(6)?,
        template: row.get(7)?,
    })
}

fn migrate(conn: &Connection) -> anyhow::Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version > SCHEMA_VERSION {
        bail!("database was created by a newer version of SchoolScribe (schema {version})");
    }
    if version < 1 {
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE IF NOT EXISTS meetings (
                 id TEXT PRIMARY KEY,
                 title TEXT NOT NULL,
                 started_at TEXT NOT NULL,
                 ended_at TEXT,
                 duration_ms INTEGER,
                 audio_path TEXT NOT NULL,
                 status TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS segments (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 meeting_id TEXT NOT NULL REFERENCES meetings(id) ON DELETE CASCADE,
                 start_ms INTEGER NOT NULL,
                 end_ms INTEGER NOT NULL,
                 text TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_segments_meeting_start
                 ON segments(meeting_id, start_ms);
             PRAGMA user_version = 1;
             COMMIT;",
        )
        .context("applying database migration v1")?;
    }
    if version < 2 {
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE IF NOT EXISTS summaries (
                 meeting_id TEXT PRIMARY KEY REFERENCES meetings(id) ON DELETE CASCADE,
                 markdown TEXT NOT NULL,
                 model TEXT NOT NULL,
                 created_at TEXT NOT NULL
             );
             PRAGMA user_version = 2;
             COMMIT;",
        )
        .context("applying database migration v2")?;
    }
    if version < 3 {
        conn.execute_batch(
            "BEGIN; ALTER TABLE segments ADD COLUMN speaker TEXT; PRAGMA user_version = 3; COMMIT;",
        )
        .context("applying database migration v3")?;
    }
    if version < 4 {
        conn.execute_batch(
            "BEGIN; ALTER TABLE meetings ADD COLUMN template TEXT; PRAGMA user_version = 4; COMMIT;",
        )
        .context("applying database migration v4")?;
    }
    if version < 5 {
        // Files queued for deletion, written in the same transaction that deletes the meeting row,
        // so a crash between "row gone" and "file gone" can never forget the file.
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE IF NOT EXISTS pending_deletions (
                 path TEXT PRIMARY KEY,
                 queued_at TEXT NOT NULL,
                 attempts INTEGER NOT NULL DEFAULT 0,
                 last_error TEXT
             );
             PRAGMA user_version = 5;
             COMMIT;",
        )
        .context("applying database migration v5")?;
    }
    if version < 6 {
        // The teacher's own notes for a meeting (typed while recording or afterwards).
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE IF NOT EXISTS notes (
                 meeting_id TEXT PRIMARY KEY REFERENCES meetings(id) ON DELETE CASCADE,
                 text TEXT NOT NULL,
                 updated_at TEXT NOT NULL
             );
             PRAGMA user_version = 6;
             COMMIT;",
        )
        .context("applying database migration v6")?;
    }
    Ok(())
}

impl Store {
    /// Opens/creates the DB, applies migrations, marks meetings left "recording" as "interrupted".
    pub fn open(db_path: &Path) -> anyhow::Result<Self> {
        if let Some(parent) = db_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating folder {}", parent.display()))?;
        }
        let conn = Connection::open(db_path)
            .with_context(|| format!("opening database {}", db_path.display()))?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")
            .context("enabling WAL mode")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        // Deleted rows are overwritten with zeros instead of lingering in free pages.
        conn.pragma_update(None, "secure_delete", true)?;
        migrate(&conn)?;

        let recovered = conn.execute(
            "UPDATE meetings SET status = 'interrupted' WHERE status = 'recording'",
            [],
        )?;
        if recovered > 0 {
            log::warn!("marked {recovered} unfinished meeting(s) as interrupted");
        }
        conn.execute(
            "UPDATE meetings SET duration_ms =
                 (SELECT MAX(end_ms) FROM segments WHERE meeting_id = meetings.id)
             WHERE duration_ms IS NULL AND status = 'interrupted'
               AND EXISTS (SELECT 1 FROM segments WHERE meeting_id = meetings.id)",
            [],
        )?;

        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn create_meeting(&self, title: &str, audio_path: &str) -> anyhow::Result<Meeting> {
        let now = Local::now();
        let title = title.trim();
        let title = if title.is_empty() {
            format!("Meeting {}", format_date(&now))
        } else {
            title.to_string()
        };
        let meeting = Meeting {
            id: uuid::Uuid::new_v4().to_string(),
            title,
            started_at: now.to_rfc3339(),
            ended_at: None,
            duration_ms: None,
            audio_path: audio_path.to_string(),
            status: "recording".to_string(),
            template: None,
        };
        self.lock()
            .execute(
                "INSERT INTO meetings (id, title, started_at, ended_at, duration_ms, audio_path, status)
                 VALUES (?1, ?2, ?3, NULL, NULL, ?4, 'recording')",
                params![meeting.id, meeting.title, meeting.started_at, meeting.audio_path],
            )
            .context("saving new meeting")?;
        Ok(meeting)
    }

    pub fn add_segment(
        &self,
        meeting_id: &str,
        start_ms: u64,
        end_ms: u64,
        text: &str,
        speaker: Option<&str>,
    ) -> anyhow::Result<i64> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO segments (meeting_id, start_ms, end_ms, text, speaker) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![meeting_id, to_i64(start_ms), to_i64(end_ms), text, speaker],
        )
        .with_context(|| format!("saving transcript segment (meeting {meeting_id} may not exist)"))?;
        Ok(conn.last_insert_rowid())
    }

    pub fn finish_meeting(&self, id: &str, duration_ms: u64) -> anyhow::Result<Meeting> {
        let conn = self.lock();
        let ended = Local::now().to_rfc3339();
        let n = conn.execute(
            "UPDATE meetings SET ended_at = ?1, duration_ms = ?2, status = 'done' WHERE id = ?3",
            params![ended, to_i64(duration_ms), id],
        )?;
        if n == 0 {
            bail!("meeting not found: {id}");
        }
        conn.query_row(
            &format!("SELECT {MEETING_COLS} FROM meetings WHERE id = ?1"),
            [id],
            meeting_from_row,
        )
        .map_err(|e| anyhow!(e))
    }

    /// Newest first.
    pub fn list_meetings(&self) -> anyhow::Result<Vec<Meeting>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {MEETING_COLS} FROM meetings ORDER BY started_at DESC, rowid DESC"
        ))?;
        let rows = stmt.query_map([], meeting_from_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn get_meeting(&self, id: &str) -> anyhow::Result<Option<Meeting>> {
        Ok(self
            .lock()
            .query_row(
                &format!("SELECT {MEETING_COLS} FROM meetings WHERE id = ?1"),
                [id],
                meeting_from_row,
            )
            .optional()?)
    }

    /// Ordered by start_ms.
    pub fn segments(&self, meeting_id: &str) -> anyhow::Result<Vec<SegmentRow>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT id, start_ms, end_ms, text, speaker FROM segments
             WHERE meeting_id = ?1 ORDER BY start_ms, id",
        )?;
        let rows = stmt.query_map([meeting_id], |r| {
            Ok(SegmentRow {
                id: r.get(0)?,
                start_ms: to_u64(r.get(1)?),
                end_ms: to_u64(r.get(2)?),
                text: r.get(3)?,
                speaker: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn rename_meeting(&self, id: &str, title: &str) -> anyhow::Result<()> {
        let title = title.trim();
        if title.is_empty() {
            bail!("The meeting title can't be empty.");
        }
        let n = self
            .lock()
            .execute("UPDATE meetings SET title = ?1 WHERE id = ?2", params![title, id])?;
        if n == 0 {
            bail!("meeting not found: {id}");
        }
        Ok(())
    }

    pub fn set_template(&self, id: &str, template: &str) -> anyhow::Result<()> {
        self.lock().execute("UPDATE meetings SET template = ?1 WHERE id = ?2", params![template, id])?;
        Ok(())
    }

    /// Sets the speaker of many lines at once (after "identify speakers").
    pub fn set_speakers(&self, meeting_id: &str, labels: &[(i64, String)]) -> anyhow::Result<()> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        for (id, label) in labels {
            tx.execute(
                "UPDATE segments SET speaker = ?1 WHERE id = ?2 AND meeting_id = ?3",
                params![label, id, meeting_id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Renames a speaker everywhere in one meeting (renaming onto an existing name merges them).
    pub fn rename_speaker(&self, meeting_id: &str, old: &str, new: &str) -> anyhow::Result<()> {
        let new = new.trim();
        if new.is_empty() {
            bail!("A speaker needs a name.");
        }
        self.lock().execute(
            "UPDATE segments SET speaker = ?1 WHERE meeting_id = ?2 AND speaker = ?3",
            params![new, meeting_id, old],
        )?;
        Ok(())
    }

    /// Distinct speakers of a meeting, in order of first appearance.
    pub fn speakers(&self, meeting_id: &str) -> anyhow::Result<Vec<String>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT speaker FROM segments WHERE meeting_id = ?1 AND speaker IS NOT NULL
             GROUP BY speaker ORDER BY MIN(start_ms)",
        )?;
        let rows = stmt.query_map([meeting_id], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Saves (replaces) the meeting's summary.
    pub fn save_summary(&self, meeting_id: &str, markdown: &str, model: &str) -> anyhow::Result<()> {
        self.lock()
            .execute(
                "INSERT INTO summaries (meeting_id, markdown, model, created_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(meeting_id) DO UPDATE SET markdown = excluded.markdown,
                     model = excluded.model, created_at = excluded.created_at",
                params![meeting_id, markdown, model, Local::now().to_rfc3339()],
            )
            .context("saving the summary")?;
        Ok(())
    }

    /// Replaces `find` with `replace` (exact, case-sensitive) in the meeting's minutes and, if
    /// `transcript`, in its transcript lines too. Returns (minutes changed, transcript lines changed).
    pub fn replace_text(&self, meeting_id: &str, find: &str, replace: &str, transcript: bool) -> anyhow::Result<(bool, usize)> {
        if find.trim().is_empty() {
            bail!("Type the word to replace.");
        }
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let md: Option<String> =
            tx.query_row("SELECT markdown FROM summaries WHERE meeting_id = ?1", [meeting_id], |r| r.get(0)).optional()?;
        let mut changed = false;
        if let Some(md) = md.filter(|m| m.contains(find)) {
            tx.execute("UPDATE summaries SET markdown = ?1 WHERE meeting_id = ?2", params![md.replace(find, replace), meeting_id])?;
            changed = true;
        }
        let lines = if transcript {
            tx.execute(
                "UPDATE segments SET text = replace(text, ?2, ?3) WHERE meeting_id = ?1 AND instr(text, ?2) > 0",
                params![meeting_id, find, replace],
            )?
        } else {
            0
        };
        tx.commit()?;
        Ok((changed, lines))
    }

    /// Saves (replaces) the meeting's notes. Empty notes remove the row.
    pub fn save_notes(&self, meeting_id: &str, text: &str) -> anyhow::Result<()> {
        let conn = self.lock();
        if text.trim().is_empty() {
            conn.execute("DELETE FROM notes WHERE meeting_id = ?1", [meeting_id])?;
            return Ok(());
        }
        conn.execute(
            "INSERT INTO notes (meeting_id, text, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(meeting_id) DO UPDATE SET text = excluded.text, updated_at = excluded.updated_at",
            params![meeting_id, text, Local::now().to_rfc3339()],
        )
        .with_context(|| format!("saving notes (meeting {meeting_id} may not exist)"))?;
        Ok(())
    }

    pub fn notes(&self, meeting_id: &str) -> anyhow::Result<Option<String>> {
        Ok(self
            .lock()
            .query_row("SELECT text FROM notes WHERE meeting_id = ?1", [meeting_id], |r| r.get(0))
            .optional()?)
    }

    /// The model recorded with the meeting's summary (a model file name, or "edited").
    pub fn summary_model(&self, meeting_id: &str) -> anyhow::Result<Option<String>> {
        Ok(self
            .lock()
            .query_row("SELECT model FROM summaries WHERE meeting_id = ?1", [meeting_id], |r| r.get(0))
            .optional()?)
    }

    pub fn summary(&self, meeting_id: &str) -> anyhow::Result<Option<String>> {
        Ok(self
            .lock()
            .query_row("SELECT markdown FROM summaries WHERE meeting_id = ?1", [meeting_id], |r| r.get(0))
            .optional()?)
    }

    /// Marks a finished meeting whose audio file had problems ("interrupted"), returning the row.
    pub fn mark_interrupted(&self, id: &str) -> anyhow::Result<Meeting> {
        let conn = self.lock();
        conn.execute("UPDATE meetings SET status = 'interrupted' WHERE id = ?1", [id])?;
        conn.query_row(&format!("SELECT {MEETING_COLS} FROM meetings WHERE id = ?1"), [id], meeting_from_row)
            .map_err(|e| anyhow!(e))
    }

    /// Deletes the meeting (segments and summary cascade) and, in the same transaction, queues its
    /// audio file in `pending_deletions`. Returns the audio path ("" if it was already removed).
    /// The caller then runs its file purge; a crash before that leaves the path queued.
    pub fn delete_meeting(&self, id: &str) -> anyhow::Result<Option<String>> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let path: Option<String> = tx
            .query_row("SELECT audio_path FROM meetings WHERE id = ?1", [id], |r| r.get(0))
            .optional()?;
        if let Some(p) = &path {
            queue(&tx, p)?;
            tx.execute("DELETE FROM meetings WHERE id = ?1", [id])?;
        }
        tx.commit()?;
        Ok(path)
    }

    /// "Delete audio now (keep notes)": queues the meeting's audio file and clears `audio_path`.
    /// Returns the queued path (None if the meeting doesn't exist or has no audio any more).
    pub fn delete_audio(&self, id: &str) -> anyhow::Result<Option<String>> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let path: Option<String> = tx
            .query_row("SELECT audio_path FROM meetings WHERE id = ?1", [id], |r| r.get(0))
            .optional()?;
        let path = path.filter(|p| !p.is_empty());
        if let Some(p) = &path {
            queue(&tx, p)?;
            tx.execute("UPDATE meetings SET audio_path = '' WHERE id = ?1", [id])?;
        }
        tx.commit()?;
        Ok(path)
    }

    /// Files still waiting to be deleted (oldest first).
    pub fn pending_deletions(&self) -> anyhow::Result<Vec<PendingDeletion>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT path, attempts, last_error FROM pending_deletions ORDER BY queued_at, path",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(PendingDeletion { path: r.get(0)?, attempts: to_u64(r.get(1)?), last_error: r.get(2)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// The file is gone (deleted, or it never existed): forget it.
    pub fn deletion_done(&self, path: &str) -> anyhow::Result<()> {
        self.lock().execute("DELETE FROM pending_deletions WHERE path = ?1", [path])?;
        Ok(())
    }

    /// The file could not be deleted this time; keep it queued and remember why.
    pub fn deletion_failed(&self, path: &str, error: &str) -> anyhow::Result<()> {
        self.lock().execute(
            "UPDATE pending_deletions SET attempts = attempts + 1, last_error = ?2 WHERE path = ?1",
            params![path, error],
        )?;
        Ok(())
    }

    /// Test helper for callers' tests (e.g. retention): back-dates a meeting.
    #[doc(hidden)]
    pub fn debug_set_started_at(&self, id: &str, started_at: &str) -> anyhow::Result<()> {
        self.lock().execute("UPDATE meetings SET started_at = ?1 WHERE id = ?2", params![started_at, id])?;
        Ok(())
    }

    /// Moves the write-ahead log into the database file and truncates it, so deleted rows don't
    /// linger in the -wal file. Best effort.
    pub fn checkpoint(&self) {
        if let Err(e) = self.lock().execute_batch("PRAGMA wal_checkpoint(TRUNCATE);") {
            log::warn!("database checkpoint failed: {e}");
        }
    }
}

/// A file queued for deletion.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PendingDeletion {
    pub path: String,
    pub attempts: u64,
    pub last_error: Option<String>,
}

fn queue(tx: &rusqlite::Transaction<'_>, path: &str) -> anyhow::Result<()> {
    if !path.is_empty() {
        tx.execute(
            "INSERT OR IGNORE INTO pending_deletions (path, queued_at) VALUES (?1, ?2)",
            params![path, Local::now().to_rfc3339()],
        )
        .context("queueing the recording for deletion")?;
    }
    Ok(())
}

fn format_date<Tz: chrono::TimeZone>(dt: &DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    dt.format("%a %-d %b %Y, %-I:%M %P").to_string()
}

fn format_date_str(s: &str) -> String {
    match DateTime::parse_from_rfc3339(s) {
        Ok(dt) => format_date(&dt),
        Err(_) => s.to_string(),
    }
}

/// h:mm:ss for a total duration.
fn format_hms(ms: u64) -> String {
    let secs = ms / 1000;
    format!("{}:{:02}:{:02}", secs / 3600, (secs / 60) % 60, secs % 60)
}

/// mm:ss, or h:mm:ss at one hour and beyond.
fn format_stamp(ms: u64) -> String {
    let secs = ms / 1000;
    if secs >= 3600 {
        format_hms(ms)
    } else {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
}

fn who(s: &SegmentRow) -> String {
    s.speaker.as_deref().map(|n| format!("{n}: ")).unwrap_or_default()
}

/// Plain text or Markdown transcript: title, date, duration, then "[mm:ss] text" lines.
pub fn export(meeting: &Meeting, segments: &[SegmentRow], format: ExportFormat) -> String {
    let date = format_date_str(&meeting.started_at);
    let duration = meeting.duration_ms.map(format_hms);
    let mut out = String::new();
    match format {
        ExportFormat::Txt => {
            out.push_str(&meeting.title);
            out.push('\n');
            out.push_str(&format!("Date: {date}\n"));
            if let Some(d) = &duration {
                out.push_str(&format!("Duration: {d}\n"));
            }
            out.push('\n');
            for s in segments {
                out.push_str(&format!("[{}] {}{}\n", format_stamp(s.start_ms), who(s), s.text));
            }
        }
        ExportFormat::Markdown => {
            out.push_str(&format!("# {}\n\n", meeting.title));
            match &duration {
                Some(d) => out.push_str(&format!("_{date} · {d}_\n\n")),
                None => out.push_str(&format!("_{date}_\n\n")),
            }
            let lines: Vec<String> = segments
                .iter()
                .map(|s| format!("**[{}]** {}{}", format_stamp(s.start_ms), who(s), s.text))
                .collect();
            out.push_str(&lines.join("\n\n"));
            if !lines.is_empty() {
                out.push('\n');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speakers_set_rename_merge_and_export() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(&dir.path().join("t.db")).unwrap();
        let m = s.create_meeting("Staff", "a.wav").unwrap();
        let a = s.add_segment(&m.id, 0, 1000, "hello", Some("You")).unwrap();
        let b = s.add_segment(&m.id, 1000, 2000, "hi", Some("Others")).unwrap();
        let c = s.add_segment(&m.id, 2000, 3000, "yes", Some("Others")).unwrap();
        s.set_speakers(&m.id, &[(b, "Speaker 1".into()), (c, "Speaker 2".into())]).unwrap();
        assert_eq!(s.speakers(&m.id).unwrap(), vec!["You", "Speaker 1", "Speaker 2"]);
        s.rename_speaker(&m.id, "Speaker 1", "Priya").unwrap();
        s.rename_speaker(&m.id, "Speaker 2", "Priya").unwrap(); // merge
        assert_eq!(s.speakers(&m.id).unwrap(), vec!["You", "Priya"]);
        assert!(s.rename_speaker(&m.id, "Priya", "  ").is_err());
        let txt = export(&m, &s.segments(&m.id).unwrap(), ExportFormat::Txt);
        assert!(txt.contains("[00:01] Priya: hi"), "{txt}");
        let _ = a;
    }

    #[test]
    fn delete_queues_the_audio_file_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(&dir.path().join("t.db")).unwrap();
        let m = s.create_meeting("A", "C:/rec/a.wav").unwrap();
        let m2 = s.create_meeting("B", "C:/rec/b.wav").unwrap();
        assert_eq!(s.delete_meeting(&m.id).unwrap().as_deref(), Some("C:/rec/a.wav"));
        assert!(s.get_meeting(&m.id).unwrap().is_none());
        assert_eq!(s.pending_deletions().unwrap().len(), 1);
        // Unknown id: nothing queued, nothing deleted.
        assert_eq!(s.delete_meeting("nope").unwrap(), None);
        // Delete audio only: row stays, path cleared, file queued once.
        assert_eq!(s.delete_audio(&m2.id).unwrap().as_deref(), Some("C:/rec/b.wav"));
        assert_eq!(s.get_meeting(&m2.id).unwrap().unwrap().audio_path, "");
        assert_eq!(s.delete_audio(&m2.id).unwrap(), None);
        // Deleting the meeting afterwards queues nothing new ("" is never queued).
        s.delete_meeting(&m2.id).unwrap();
        let p = s.pending_deletions().unwrap();
        assert_eq!(p.len(), 2);
        s.deletion_failed(&p[0].path, "locked").unwrap();
        let p2 = s.pending_deletions().unwrap();
        assert_eq!(p2[0].attempts, 1);
        assert_eq!(p2[0].last_error.as_deref(), Some("locked"));
        s.deletion_done(&p[0].path).unwrap();
        s.deletion_done(&p[1].path).unwrap();
        assert!(s.pending_deletions().unwrap().is_empty());
        s.checkpoint();
        let sd: i64 = s.lock().query_row("PRAGMA secure_delete", [], |r| r.get(0)).unwrap();
        assert_eq!(sd, 1);
    }

    #[test]
    fn replace_text_in_minutes_and_transcript() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(&dir.path().join("t.db")).unwrap();
        let m = s.create_meeting("A", "a.wav").unwrap();
        s.add_segment(&m.id, 0, 1, "Leam read well", None).unwrap();
        s.add_segment(&m.id, 1, 2, "no name here", None).unwrap();
        s.save_summary(&m.id, "## Overview\nLeam and Leam's mum", "g").unwrap();
        assert_eq!(s.replace_text(&m.id, "Leam", "Liam", false).unwrap(), (true, 0));
        assert_eq!(s.summary(&m.id).unwrap().as_deref(), Some("## Overview\nLiam and Liam's mum"));
        assert_eq!(s.segments(&m.id).unwrap()[0].text, "Leam read well", "transcript untouched when not asked");
        assert_eq!(s.replace_text(&m.id, "Leam", "Liam", true).unwrap(), (false, 1));
        assert_eq!(s.segments(&m.id).unwrap()[0].text, "Liam read well");
        assert!(s.replace_text(&m.id, " ", "x", true).is_err());
    }

    #[test]
    fn reopen_after_all_migrations() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("t.db");
        drop(Store::open(&p).unwrap());
        drop(Store::open(&p).unwrap()); // must not re-run migrations
    }

    #[test]
    fn notes_save_replace_clear_and_cascade() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(&dir.path().join("t.db")).unwrap();
        let m = s.create_meeting("Staff", "a.wav").unwrap();
        assert_eq!(s.notes(&m.id).unwrap(), None);
        s.save_notes(&m.id, "Ask Sam about buses").unwrap();
        s.save_notes(&m.id, "Ask Sam about buses\nBook hall").unwrap();
        assert_eq!(s.notes(&m.id).unwrap().as_deref(), Some("Ask Sam about buses\nBook hall"));
        s.save_notes(&m.id, "   ").unwrap();
        assert_eq!(s.notes(&m.id).unwrap(), None, "empty notes are removed");
        s.save_notes(&m.id, "kept").unwrap();
        assert!(s.save_notes("no-such-meeting", "x").is_err());
        s.delete_meeting(&m.id).unwrap();
        assert_eq!(s.notes(&m.id).unwrap(), None);
    }

    #[test]
    fn summary_save_replace_and_cascade() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(&dir.path().join("t.db")).unwrap();
        let m = s.create_meeting("Staff", "a.wav").unwrap();
        assert_eq!(s.summary(&m.id).unwrap(), None);
        s.save_summary(&m.id, "## Overview\nOne", "gemma").unwrap();
        s.save_summary(&m.id, "## Overview\nTwo", "gemma").unwrap();
        assert_eq!(s.summary(&m.id).unwrap().as_deref(), Some("## Overview\nTwo"));
        assert_eq!(s.summary_model(&m.id).unwrap().as_deref(), Some("gemma"));
        s.delete_meeting(&m.id).unwrap();
        assert_eq!(s.summary(&m.id).unwrap(), None);
    }
    use tempfile::TempDir;

    fn open_tmp() -> (TempDir, Store, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("sub").join("test.db");
        let store = Store::open(&path).unwrap();
        (dir, store, path)
    }

    #[test]
    fn store_is_send_sync() {
        fn check<T: Send + Sync>() {}
        check::<Store>();
    }

    #[test]
    fn open_creates_parent_and_pragmas() {
        let (_d, store, path) = open_tmp();
        assert!(path.exists());
        let conn = store.lock();
        let mode: String = conn.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
        assert_eq!(mode.to_lowercase(), "wal");
        let fk: i64 = conn.query_row("PRAGMA foreign_keys", [], |r| r.get(0)).unwrap();
        assert_eq!(fk, 1);
        let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v, SCHEMA_VERSION);
    }

    #[test]
    fn reopen_is_idempotent_and_keeps_data() {
        let (_d, store, path) = open_tmp();
        let m = store.create_meeting("Keep me", "a.wav").unwrap();
        store.add_segment(&m.id, 0, 1000, "hello", None).unwrap();
        store.finish_meeting(&m.id, 5000).unwrap();
        drop(store);
        for _ in 0..2 {
            let s = Store::open(&path).unwrap();
            let got = s.get_meeting(&m.id).unwrap().unwrap();
            assert_eq!(got.title, "Keep me");
            assert_eq!(got.status, "done");
            assert_eq!(s.segments(&m.id).unwrap().len(), 1);
        }
    }

    #[test]
    fn interrupted_recovery() {
        let (_d, store, path) = open_tmp();
        let a = store.create_meeting("With segments", "a.wav").unwrap();
        store.add_segment(&a.id, 0, 2000, "one", None).unwrap();
        store.add_segment(&a.id, 2000, 9500, "two", None).unwrap();
        let b = store.create_meeting("No segments", "b.wav").unwrap();
        let c = store.create_meeting("Finished", "c.wav").unwrap();
        store.finish_meeting(&c.id, 1234).unwrap();
        drop(store);

        let s = Store::open(&path).unwrap();
        let a2 = s.get_meeting(&a.id).unwrap().unwrap();
        assert_eq!(a2.status, "interrupted");
        assert_eq!(a2.duration_ms, Some(9500));
        let b2 = s.get_meeting(&b.id).unwrap().unwrap();
        assert_eq!(b2.status, "interrupted");
        assert_eq!(b2.duration_ms, None);
        let c2 = s.get_meeting(&c.id).unwrap().unwrap();
        assert_eq!(c2.status, "done");
        assert_eq!(c2.duration_ms, Some(1234));
    }

    #[test]
    fn crud_roundtrip() {
        let (_d, store, _p) = open_tmp();
        let m = store.create_meeting("  Weekly sync  ", "x.wav").unwrap();
        assert_eq!(m.title, "Weekly sync");
        assert_eq!(m.status, "recording");
        assert!(m.ended_at.is_none());
        assert!(DateTime::parse_from_rfc3339(&m.started_at).is_ok());
        assert_eq!(store.get_meeting(&m.id).unwrap().unwrap().audio_path, "x.wav");

        let done = store.finish_meeting(&m.id, 61_000).unwrap();
        assert_eq!(done.status, "done");
        assert_eq!(done.duration_ms, Some(61_000));
        assert!(done.ended_at.is_some());

        store.rename_meeting(&m.id, "  Renamed ").unwrap();
        assert_eq!(store.get_meeting(&m.id).unwrap().unwrap().title, "Renamed");
        assert!(store.rename_meeting(&m.id, "   ").is_err());
        assert!(store.rename_meeting("nope", "x").is_err());
        assert!(store.finish_meeting("nope", 1).is_err());
        assert!(store.get_meeting("nope").unwrap().is_none());
        assert!(store.add_segment("nope", 0, 1, "x", None).is_err());
    }

    #[test]
    fn default_title() {
        let (_d, store, _p) = open_tmp();
        for t in ["", "   \t"] {
            let m = store.create_meeting(t, "x.wav").unwrap();
            let rest = m.title.strip_prefix("Meeting ").expect("prefix");
            // e.g. "Thu 27 Nov 2026, 2:05 pm" is the date without weekday after "Meeting "
            assert!(rest.contains(", "), "{rest}");
            assert!(rest.ends_with("am") || rest.ends_with("pm"), "{rest}");
        }
    }

    #[test]
    fn list_newest_first() {
        let (_d, store, _p) = open_tmp();
        let a = store.create_meeting("A", "a").unwrap();
        std::thread::sleep(Duration::from_millis(5));
        let b = store.create_meeting("B", "b").unwrap();
        let ids: Vec<_> = store.list_meetings().unwrap().into_iter().map(|m| m.id).collect();
        assert_eq!(ids, vec![b.id, a.id]);
    }

    #[test]
    fn segments_ordered_by_start() {
        let (_d, store, _p) = open_tmp();
        let m = store.create_meeting("M", "m").unwrap();
        store.add_segment(&m.id, 5000, 6000, "late", None).unwrap();
        store.add_segment(&m.id, 0, 1000, "early", None).unwrap();
        store.add_segment(&m.id, 2000, 3000, "mid", None).unwrap();
        let texts: Vec<_> = store.segments(&m.id).unwrap().into_iter().map(|s| s.text).collect();
        assert_eq!(texts, ["early", "mid", "late"]);
    }

    #[test]
    fn delete_cascades() {
        let (_d, store, _p) = open_tmp();
        let m = store.create_meeting("M", "path/m.wav").unwrap();
        let other = store.create_meeting("O", "o.wav").unwrap();
        store.add_segment(&m.id, 0, 1, "x", None).unwrap();
        store.add_segment(&other.id, 0, 1, "y", None).unwrap();
        assert_eq!(store.delete_meeting(&m.id).unwrap().as_deref(), Some("path/m.wav"));
        assert!(store.get_meeting(&m.id).unwrap().is_none());
        assert!(store.segments(&m.id).unwrap().is_empty());
        assert_eq!(store.segments(&other.id).unwrap().len(), 1);
        let count: i64 = store
            .lock()
            .query_row("SELECT COUNT(*) FROM segments", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1);
        assert_eq!(store.delete_meeting(&m.id).unwrap(), None);
    }

    fn sample_meeting(duration: Option<u64>) -> Meeting {
        Meeting {
            id: "id".into(),
            title: "Budget review".into(),
            started_at: "2026-11-27T14:05:00+10:00".into(),
            ended_at: None,
            duration_ms: duration,
            audio_path: "a.wav".into(),
            status: "done".into(),
            template: None,
        }
    }

    fn seg(start_ms: u64, text: &str) -> SegmentRow {
        SegmentRow { id: 0, start_ms, end_ms: start_ms + 500, text: text.into(), speaker: None }
    }

    #[test]
    fn export_txt() {
        let m = sample_meeting(Some(3_725_000));
        let segs = [seg(0, "Hello"), seg(75_000, "World"), seg(3_661_000, "Late")];
        let out = export(&m, &segs, ExportFormat::Txt);
        assert_eq!(
            out,
            "Budget review\nDate: Fri 27 Nov 2026, 2:05 pm\nDuration: 1:02:05\n\n\
             [00:00] Hello\n[01:15] World\n[1:01:01] Late\n"
        );
    }

    #[test]
    fn export_txt_without_duration() {
        let out = export(&sample_meeting(None), &[seg(1000, "Hi")], ExportFormat::Txt);
        assert_eq!(out, "Budget review\nDate: Fri 27 Nov 2026, 2:05 pm\n\n[00:01] Hi\n");
    }

    #[test]
    fn export_markdown() {
        let m = sample_meeting(Some(125_000));
        let segs = [seg(0, "Hello"), seg(3_600_000, "Hour mark")];
        let out = export(&m, &segs, ExportFormat::Markdown);
        assert_eq!(
            out,
            "# Budget review\n\n_Fri 27 Nov 2026, 2:05 pm · 0:02:05_\n\n\
             **[00:00]** Hello\n\n**[1:00:00]** Hour mark\n"
        );
    }

    #[test]
    fn export_markdown_no_duration_no_segments() {
        let out = export(&sample_meeting(None), &[], ExportFormat::Markdown);
        assert_eq!(out, "# Budget review\n\n_Fri 27 Nov 2026, 2:05 pm_\n\n");
    }
}
