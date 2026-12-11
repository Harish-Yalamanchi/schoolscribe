//! SchoolScribe local meeting summaries: llama.cpp (via llama-cpp-2) running Gemma 4 E4B on the CPU.
//!
//! Light on the laptop: the model is loaded only for a summary and dropped afterwards (the caller
//! owns `Summarizer`), thread count is capped by the caller, and long meetings are read in
//! blocks (see `sections`) so the context (and its memory) stays small.

pub mod ask;
pub mod prepare;
pub mod estimate;
mod meter;
pub mod evidence;
pub mod download;
pub mod email;
pub mod languages;
pub mod sections;
pub mod templates;

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, anyhow, bail};
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{LlamaChatMessage, LlamaModel};
use llama_cpp_2::sampling::LlamaSampler;
use serde::Serialize;

pub const MODEL_FILE: &str = "gemma-4-E4B-it-Q4_K_M.gguf";
/// The smaller model of 0.10 and earlier. Deleted once the new one is in place.
pub const OLD_E2B_FILE: &str = "gemma-4-E2B-it-Q4_K_M.gguf";
/// The largest context any job may use. Each job gets only what it needs (prompt + answer, rounded
/// up to `CTX_STEP`), because llama.cpp reserves memory for the whole window: minutes and
/// emails stay light; only long Ask questions and rewrites use more.
const N_CTX_MAX: usize = 16_384;
const CTX_STEP: usize = 1024;
/// The error text of every job stopped with Cancel (the app shows it as "stopped", not as a failure).
pub const CANCELLED: &str = "Stopped. Nothing was changed.";
const N_BATCH: usize = 256; // smaller batches = smaller compute buffers (less RAM)
/// Low temperature for minutes: steadier, closer to the transcript.
const MINUTES_TEMPERATURE: f32 = 0.1;

/// Context for a job: prompt + answer + a small margin, rounded up, never above `N_CTX_MAX`.
/// None when it can't fit at all.
fn ctx_size(prompt_tokens: usize, max_new: usize) -> Option<usize> {
    let need = prompt_tokens + max_new + 64;
    (need <= N_CTX_MAX).then(|| need.div_ceil(CTX_STEP) * CTX_STEP).map(|n| n.min(N_CTX_MAX))
}

pub fn model_path(app_data: &Path) -> PathBuf {
    app_data.join("models").join("summary").join(MODEL_FILE)
}

/// Shown to people: "Written by Gemma 4 E4B".
pub const MODEL_DISPLAY: &str = "Gemma 4 E4B";

/// On exported minutes nobody has edited yet (the app shows its own version of this line).
pub const DRAFT_NOTICE: &str = "Draft written by AI. It can make mistakes: check it against the transcript before you share it.";

/// Summaries written by an earlier version with the optional Qwen model keep their label.
const OLD_QWEN_FILE: &str = "Qwen3.5-4B-Q4_K_M.gguf";

/// What to show for the model stored with a summary: a model file name, or "edited".
pub fn written_by(stored: &str) -> String {
    match stored {
        "edited" => "Edited by you".to_string(),
        f if f == MODEL_FILE => format!("Written by {MODEL_DISPLAY}"),
        f if f == OLD_QWEN_FILE => "Written by Qwen3.5 4B".to_string(),
        f if f == OLD_E2B_FILE => "Written by Gemma 4 E2B".to_string(),
        other => format!("Written by {other}"),
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// "loading" | "reading" | "grouping" | "writing"
    pub stage: String,
    pub done: u32,
    pub total: u32,
    /// Which part of the meeting is being read (from 1), out of `parts`; 0 when it doesn't apply.
    pub part: u32,
    pub parts: u32,
}

impl Progress {
    pub fn new(stage: &str, done: u32, total: u32) -> Self {
        Self { stage: stage.into(), done, total, part: 0, parts: 0 }
    }
}

fn backend() -> anyhow::Result<&'static LlamaBackend> {
    static BACKEND: OnceLock<Result<LlamaBackend, String>> = OnceLock::new();
    BACKEND
        .get_or_init(|| {
            LlamaBackend::init().map_err(|e| e.to_string()).map(|mut b| {
                b.void_logs(); // keep llama.cpp's own logging out of our log
                b
            })
        })
        .as_ref()
        .map_err(|e| anyhow!("Could not start the summary engine: {e}"))
}

pub struct Summarizer {
    model: LlamaModel,
    threads: i32,
    stats: std::sync::Mutex<Stats>,
    /// Speed saved from earlier runs on this computer, for the progress bar's time weighting.
    speed_hint: std::sync::Mutex<estimate::Speed>,
}

/// Emit a progress update every this many written tokens.
const PROGRESS_EVERY: usize = 16;

/// Tokens read / written and the time each took, over this model's jobs (for the time estimate).
#[derive(Default)]
struct Stats {
    read_tokens: usize,
    read_secs: f64,
    write_tokens: usize,
    write_secs: f64,
    chars: usize,
    char_tokens: usize,
}

impl Summarizer {
    pub fn load(model_path: &Path, threads: i32) -> anyhow::Result<Self> {
        Self::load_unless_cancelled(model_path, threads, Default::default())
    }

    /// Loads the model, stopping as soon as `cancel` is set (loading 5 GB takes a while).
    pub fn load_unless_cancelled(model_path: &Path, threads: i32, cancel: std::sync::Arc<AtomicBool>) -> anyhow::Result<Self> {
        if !model_path.is_file() {
            bail!("The summary model isn't installed ({}).", model_path.display());
        }
        let stop = std::sync::Arc::clone(&cancel);
        let params = LlamaModelParams::default().with_progress_callback(move |_| !stop.load(Ordering::Relaxed));
        let loaded = LlamaModel::load_from_file(backend()?, model_path, &params);
        if cancel.load(Ordering::Relaxed) {
            bail!("{CANCELLED}");
        }
        let model = loaded.context("The summary model file is missing or damaged")?;
        Ok(Self { model, threads: threads.clamp(1, 4), stats: Default::default(), speed_hint: Default::default() })
    }

    /// Uses the speed saved from earlier runs to weight the progress bar.
    pub fn with_speed_hint(self, speed: estimate::Speed) -> Self {
        self.set_speed_hint(speed);
        self
    }

    pub fn set_speed_hint(&self, speed: estimate::Speed) {
        *self.speed_hint.lock().unwrap() = speed;
    }

    fn hint(&self) -> estimate::Speed {
        *self.speed_hint.lock().unwrap()
    }

    /// The speed measured on this computer so far, if enough was read and written to tell.
    pub fn measured_speed(&self) -> Option<estimate::Speed> {
        let s = self.stats.lock().unwrap();
        (s.read_secs >= 2.0 && s.write_secs >= 2.0 && s.char_tokens > 0).then(|| estimate::Speed {
            read_tps: s.read_tokens as f64 / s.read_secs,
            write_tps: s.write_tokens as f64 / s.write_secs,
            chars_per_token: s.chars as f64 / s.char_tokens as f64,
        })
    }

    /// Markdown minutes from the transcript and the teacher's own notes (see `sections`). Blocking;
    /// checks `cancel` between tokens.
    pub fn summarize(
        &self,
        title: &str,
        lines: &[prepare::Line],
        notes: Option<&str>,
        template: Option<&str>,
        cancel: &AtomicBool,
        on_progress: &mut dyn FnMut(Progress),
    ) -> anyhow::Result<String> {
        let count = |s: &str| self.count_tokens(s);
        let notes = notes.map(str::trim).filter(|n| !n.is_empty());
        let tpl = templates::by_id(template);
        let mut source = sections::source_lines(lines);
        let notes_only = source.is_empty();
        if notes_only {
            source = sections::note_lines(notes.unwrap_or(""));
        }
        if source.is_empty() {
            bail!("This meeting has no transcript or notes to summarise.");
        }
        // Names the minutes may use even if this part of the meeting doesn't say them.
        let speakers: std::collections::BTreeSet<&str> = lines.iter().filter_map(|l| l.speaker).collect();
        let known = [title, notes.unwrap_or("")].into_iter().chain(speakers).collect::<Vec<_>>().join(" . ");
        let blocks = sections::split(&source, sections::BLOCK_TOKENS, &count);
        let texts: Vec<String> = blocks.iter().map(|r| sections::text_of(&source[r.clone()])).collect();
        let sizes: Vec<usize> = texts.iter().map(|t| count(t)).collect();
        {
            // Characters per token of this transcript, for later estimates.
            let mut s = self.stats.lock().unwrap();
            s.chars += texts.iter().map(String::len).sum::<usize>();
            s.char_tokens += sizes.iter().sum::<usize>();
        }
        // A meeting that fits in one read: notes on each part, then the minutes from the notes, then the jobs once more.
        let total: usize = sizes.iter().sum();
        if total <= sections::brief::MAX_TOKENS {
            use sections::brief;
            // A short meeting is read whole; notes help only when there are several parts.
            let parts = sections::split(&source, brief::PART_TOKENS, &count);
            let parts = if notes_only || parts.len() < 2 { Vec::new() } else { parts };
            let mut passes: Vec<meter::Pass> = (0..parts.len())
                .map(|i| meter::Pass { read: if i == 0 { total + 400 } else { 30 }, write: brief::NOTES_TYPICAL })
                .collect();
            passes.push(meter::Pass { read: if parts.is_empty() { total + brief::PROMPT_TOKENS } else { brief::PROMPT_TOKENS }, write: brief::typical_new(total) });
            passes.push(meter::Pass { read: 250, write: brief::ACTIONS_MAX_NEW / 2 });
            passes.push(meter::Pass { read: 150, write: brief::DECISIONS_MAX_NEW / 3 });
            let mut meter = meter::Meter::new(self.hint(), passes);
            let room = total + 400 + parts.len() * (40 + brief::NOTES_MAX_NEW) + brief::PROMPT_TOKENS + brief::MAX_NEW + brief::ACTIONS_MAX_NEW + 200 + brief::DECISIONS_MAX_NEW;
            let mut chat = self.chat(room)?;
            let mut say = |pass: usize, prompt: &str, max_new: usize| {
                chat.say(prompt, max_new, MINUTES_TEMPERATURE, cancel, &mut |r, w| {
                    let stage = if pass == 0 && w == 0 { "reading" } else { "grouping" };
                    on_progress(Progress { part: 1, parts: 1, ..Progress::new(stage, meter.at(pass, r, w), 1000) });
                })
            };
            let mut taken = Vec::new();
            for k in 0..parts.len() {
                let ask = if k == 0 { brief::notes_first(&brief::with_parts(&source, &parts), tpl, parts.len()) } else { brief::notes_next(k + 1) };
                taken.push(say(k, &ask, brief::NOTES_MAX_NEW)?.0);
            }
            let n = parts.len();
            let (raw, cut) = if n == 0 {
                say(0, &brief::prompt(tpl, Some((&sections::text_of(&source), notes_only)), 1), brief::MAX_NEW)?
            } else {
                say(n, &brief::prompt(tpl, None, n), brief::MAX_NEW)?
            };
            let (jobs, jobs_cut) = say(n + 1, &brief::actions_prompt(), brief::ACTIONS_MAX_NEW)?;
            let (decided, _) = say(n + 2, &brief::decisions_prompt(), brief::DECISIONS_MAX_NEW)?;
            #[cfg(test)]
            if std::env::var("SA_SHOW_RAW").is_ok() {
                println!("NOTES {}\nRAW {raw}\nRAW {jobs}\nRAW {decided}", taken.join("\n"));
            }
            let minutes = sections::Minutes::from_brief(&raw, cut, &jobs, jobs_cut, &decided, &source, &known, tpl);
            on_progress(Progress::new("writing", 1000, 1000));
            return Ok(minutes.finish(tpl, notes));
        }
        let n = blocks.len();
        let mut passes: Vec<meter::Pass> =
            sizes
            .iter()
            .map(|&t| (t, sections::main_topics(t, n)))
            .map(|(t, topics)| meter::Pass { read: t + sections::questions_tokens(topics), write: sections::typical_new(topics) })
            .collect();
        if n > 1 {
            passes.push(meter::Pass { read: sections::JOIN_READ, write: sections::JOIN_WRITE });
        }
        let mut meter = meter::Meter::new(self.hint(), passes);
        let mut minutes = sections::Minutes::default();
        for (i, (range, text)) in blocks.into_iter().zip(&texts).enumerate() {
            let lines = &source[range];
            let most = sections::main_topics(sizes[i], n);
            let mut chat = self.chat(sizes[i] + sections::questions_tokens(most) + sections::answers_max_new(most))?;
            let (mut read, mut written) = (0, 0);
            let mut ask = |prompt: &str, max_new: usize| -> anyhow::Result<(String, bool)> {
                let (mut r, mut w) = (0, 0);
                let out = chat.say(prompt, max_new, MINUTES_TEMPERATURE, cancel, &mut |a, b| {
                    (r, w) = (a, b);
                    let stage = if written + b == 0 { "reading" } else { "grouping" };
                    on_progress(Progress { part: i as u32 + 1, parts: n as u32, ..Progress::new(stage, meter.at(i, read + a, written + b), 1000) });
                })?;
                read += r;
                written += w;
                #[cfg(test)]
                if std::env::var("SA_SHOW_RAW").is_ok() {
                    println!("RAW {}", out.0);
                }
                Ok(out)
            };
            let (listed, _) = ask(&sections::context_prompt(text, tpl, notes_only, (i, n)), sections::CONTEXT_MAX_NEW)?;
            let listed = sections::listed_topics(&listed);
            let picked = if listed.len() > most { ask(&sections::pick_prompt(most), sections::PICK_MAX_NEW)?.0 } else { String::new() };
            let (main, others) = sections::pick(listed, &picked, most);
            for (k, topic) in main.into_iter().enumerate() {
                let (raw, cut) = ask(&sections::topic_prompt(&topic, k == 0), sections::TOPIC_MAX_NEW)?;
                minutes.add_topic(topic, &raw, cut, lines, &known);
            }
            for topic in others {
                minutes.name(topic, lines, &known);
            }
            for kind in sections::LISTS {
                let (raw, cut) = ask(&sections::list_prompt(kind, n), sections::LIST_MAX_NEW)?;
                minutes.add_list(kind, &raw, cut, lines, &known, n);
            }
            if n == 1 {
                minutes.set_overview(&ask(sections::OVERVIEW_PROMPT, sections::OVERVIEW_MAX_NEW)?.0, lines, &known);
            }
        }
        if let Some(prompt) = minutes.overview_prompt().filter(|_| n > 1) {
            let (raw, _) = self.generate_full(&prompt, sections::OVERVIEW_MAX_NEW, MINUTES_TEMPERATURE, cancel, &mut |r, w| {
                on_progress(Progress::new("grouping", meter.at(n, r, w), 1000));
            })?;
            minutes.set_overview(&raw, &source, &known);
        }
        minutes.add_carried_motions(&source);
        minutes.ask_about_numbers(&source);
        on_progress(Progress::new("writing", 1000, 1000));
        Ok(minutes.finish(tpl, notes))
    }

    /// llama.cpp's built-in (non-Jinja) template formatter doesn't know Gemma 4's markers, so fall
    /// back to Gemma 4's documented turn format (`<|turn>role\n…<turn|>`) when it fails.
    fn format_prompt(&self, user_text: &str) -> anyhow::Result<String> {
        let templated = self.model.chat_template(None).ok().and_then(|t| {
            let msg = LlamaChatMessage::new("user".into(), user_text.into()).ok()?;
            self.model.apply_chat_template(&t, &[msg], true).ok()
        });
        Ok(templated.unwrap_or_else(|| gemma4_prompt(user_text)))
    }

    fn count_tokens(&self, text: &str) -> usize {
        self.model.vocab().tokenize(text.as_bytes(), false, false).len()
    }

    /// Experimental: staff-meeting minutes from checked evidence rows (see `evidence`). Returns the
    /// rendered Markdown and the checked rows. Blocking.
    pub fn minutes_by_evidence(
        &self,
        title: &str,
        lines: &[prepare::Line],
        notes: Option<&str>,
        cancel: &AtomicBool,
    ) -> anyhow::Result<(String, Vec<evidence::Checked>, String)> {
        let turns = evidence::number_turns(lines);
        let notes = evidence::number_notes(notes.unwrap_or(""));
        if turns.is_empty() && notes.is_empty() {
            bail!("This meeting has no transcript or notes to summarise.");
        }
        let raw = self.generate_with(&evidence::prompt(title, &turns, &notes), 1000, 0.1, cancel)?;
        let checked: Vec<evidence::Checked> =
            evidence::parse_rows(&raw).into_iter().map(|r| evidence::check(r, &turns, &notes)).collect();
        Ok((evidence::render_staff(&checked), checked, raw))
    }

    /// One free-form generation (used by email drafting). Lower temperature = steadier wording.
    pub fn write(&self, user_text: &str, max_new: usize, temperature: f32, cancel: &AtomicBool) -> anyhow::Result<String> {
        self.generate_with(user_text, max_new, temperature, cancel)
    }

    fn generate_with(&self, user_text: &str, max_new: usize, temperature: f32, cancel: &AtomicBool) -> anyhow::Result<String> {
        Ok(self.generate_full(user_text, max_new, temperature, cancel, &mut |_, _| {})?.0)
    }

    /// Like `write`, reporting progress (‰ of the expected time) as it reads and writes.
    /// `expected_write`: roughly how many tokens the answer will be.
    pub fn write_with_progress(
        &self,
        user_text: &str,
        max_new: usize,
        expected_write: usize,
        temperature: f32,
        cancel: &AtomicBool,
        on_progress: &mut dyn FnMut(Progress),
    ) -> anyhow::Result<String> {
        let read = self.count_tokens(user_text) + 64;
        let mut meter = meter::Meter::new(self.hint(), vec![meter::Pass { read, write: expected_write.clamp(1, max_new) }]);
        let mut step = |r: usize, w: usize| {
            let stage = if w == 0 { "reading" } else { "writing" };
            on_progress(Progress::new(stage, meter.at(0, r, w), 1000));
        };
        step(0, 0);
        let out = self.generate_full(user_text, max_new, temperature, cancel, &mut step)?.0;
        on_progress(Progress::new("writing", 1000, 1000));
        Ok(out)
    }

    /// The text, and whether generation stopped because it reached `max_new` tokens (cut short)
    /// rather than at the model's own end of turn. `on_step`: see `Chat::say`.
    fn generate_full(
        &self,
        user_text: &str,
        max_new: usize,
        temperature: f32,
        cancel: &AtomicBool,
        on_step: &mut dyn FnMut(usize, usize),
    ) -> anyhow::Result<(String, bool)> {
        self.chat(self.count_tokens(user_text) + CHAT_TURN_TOKENS + max_new)?.say(user_text, max_new, temperature, cancel, on_step)
    }

    /// A conversation with room for `tokens` in all (messages and answers). The model keeps what it has
    /// read, so several questions about one transcript cost only one reading.
    fn chat(&self, tokens: usize) -> anyhow::Result<Chat<'_>> {
        let Some(n_ctx) = ctx_size(tokens, 0) else {
            bail!("This part of the transcript is too long for the summary model ({tokens} tokens).");
        };
        let params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(n_ctx as u32))
            .with_n_batch(N_BATCH as u32)
            .with_n_ubatch(128)
            .with_n_threads(self.threads)
            .with_n_threads_batch(self.threads);
        let ctx = self.model.new_context(backend()?, params).context("Not enough memory to run the summary model")?;
        Ok(Chat { owner: self, ctx, n_ctx, pos: 0 })
    }
}

/// The turn markers around one message.
const CHAT_TURN_TOKENS: usize = 16;

struct Chat<'a> {
    owner: &'a Summarizer,
    ctx: llama_cpp_2::context::LlamaContext<'a>,
    n_ctx: usize,
    /// Tokens read and written so far.
    pos: usize,
}

impl Chat<'_> {
    /// Sends a message and returns the answer, and whether it was cut short at `max_new` tokens.
    /// `on_step(read, written)`: called after each batch of the message is read and every
    /// `PROGRESS_EVERY` written tokens.
    fn say(
        &mut self,
        user_text: &str,
        max_new: usize,
        temperature: f32,
        cancel: &AtomicBool,
        on_step: &mut dyn FnMut(usize, usize),
    ) -> anyhow::Result<(String, bool)> {
        let vocab = self.owner.model.vocab();
        let prompt = if self.pos == 0 { self.owner.format_prompt(user_text)? } else { gemma4_next_turn(user_text) };
        // The template usually starts with <bos>; only add it ourselves if it doesn't.
        let add_bos = self.pos == 0 && !prompt.starts_with("<bos>");
        let tokens = vocab.tokenize(prompt.as_bytes(), add_bos, true);
        if self.pos + tokens.len() + max_new > self.n_ctx {
            bail!("This part of the transcript is too long for the summary model ({} tokens).", self.pos + tokens.len());
        }
        let started = std::time::Instant::now();
        let mut batch = LlamaBatch::new(N_BATCH, 1);
        let last = tokens.len() - 1;
        for (c, chunk) in tokens.chunks(N_BATCH).enumerate() {
            batch.clear();
            for (j, &t) in chunk.iter().enumerate() {
                let i = c * N_BATCH + j;
                batch.add(t, (self.pos + i) as i32, &[0], i == last)?;
            }
            self.ctx.decode(&mut batch).context("The summary model failed while reading")?;
            if cancel.load(Ordering::Relaxed) {
                bail!("{CANCELLED}");
            }
            on_step((c * N_BATCH + chunk.len()).min(tokens.len()), 0);
        }
        self.pos += tokens.len();

        let read_secs = started.elapsed().as_secs_f64();
        let writing = std::time::Instant::now();
        let mut sampler = LlamaSampler::chain_simple([
            LlamaSampler::top_k(40),
            LlamaSampler::top_p(0.9, 1),
            LlamaSampler::temp(temperature),
            LlamaSampler::dist(42),
        ]);
        let mut out = Vec::new();
        let mut logits_idx = batch.n_tokens() - 1;
        let mut hit_limit = true;
        for _ in 0..max_new {
            if cancel.load(Ordering::Relaxed) {
                bail!("{CANCELLED}");
            }
            let tok = sampler.sample(&self.ctx, logits_idx);
            if vocab.is_eog(tok) {
                hit_limit = false;
                break;
            }
            out.push(tok);
            if out.len() % PROGRESS_EVERY == 0 {
                on_step(tokens.len(), out.len());
            }
            batch.clear();
            batch.add(tok, self.pos as i32, &[0], true)?;
            self.ctx.decode(&mut batch).context("The summary model failed while writing")?;
            self.pos += 1;
            logits_idx = 0;
        }
        {
            let mut s = self.owner.stats.lock().unwrap();
            s.read_tokens += tokens.len();
            s.read_secs += read_secs;
            s.write_tokens += out.len();
            s.write_secs += writing.elapsed().as_secs_f64();
        }
        let text = String::from_utf8_lossy(&vocab.detokenize(&out, true, false)).into_owned();
        Ok((clean_output(&text), hit_limit))
    }
}

/// Ends the model's last answer and starts the next question.
fn gemma4_next_turn(user_text: &str) -> String {
    format!("<turn|>\n<|turn>user\n{user_text}<turn|>\n<|turn>model\n")
}

fn gemma4_prompt(user_text: &str) -> String {
    format!("<bos><|turn>user\n{user_text}<turn|>\n<|turn>model\n")
}

/// Removes a "thinking" section if the model wrote one, and trims.
fn clean_output(text: &str) -> String {
    let mut t = text;
    for end in ["</think>", "<channel|>"] {
        if let Some(i) = t.rfind(end) {
            t = &t[i + end.len()..];
        }
    }
    t.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_by_labels() {
        assert_eq!(written_by(MODEL_FILE), "Written by Gemma 4 E4B");
        assert_eq!(written_by(OLD_E2B_FILE), "Written by Gemma 4 E2B");
        assert_eq!(written_by(OLD_QWEN_FILE), "Written by Qwen3.5 4B");
        assert_eq!(written_by("edited"), "Edited by you");
    }

    #[test]
    fn context_is_sized_per_job() {
        // An email or short meeting stays small; the window grows only as needed, up to 16k.
        assert_eq!(ctx_size(500, 600), Some(2048));
        assert_eq!(ctx_size(5000, 1400), Some(7168));
        assert_eq!(ctx_size(12_000, 1400), Some(14_336));
        assert_eq!(ctx_size(16_000, 1400), None);
        // However long the meeting, its minutes stay well under that.
        assert!(ctx_size(sections::BLOCK_TOKENS + sections::questions_tokens(9), sections::answers_max_new(9)).unwrap() <= 12_288);
    }

    #[test]
    fn strips_thinking() {
        assert_eq!(clean_output("<think>hmm</think>\n## Overview\nHi"), "## Overview\nHi");
        assert_eq!(clean_output("  ## Overview  "), "## Overview");
    }

    #[test]
    fn summarizer_is_send_sync() {
        fn check<T: Send + Sync>() {}
        check::<Summarizer>();
    }

    /// "[mm:ss] Speaker: text" (or "[h:mm:ss] …") lines, as the integration tests read them.
    fn parse_test_transcript(raw: &str) -> Vec<(Option<u64>, Option<&str>, &str)> {
        raw.lines()
            .map(|l| {
                let (ms, rest) = match l.strip_prefix('[').and_then(|r| r.split_once("] ")) {
                    Some((time, rest)) => {
                        let secs = time.split(':').try_fold(0u64, |acc, p| p.trim().parse::<u64>().ok().map(|n| acc * 60 + n));
                        (secs.map(|s| s * 1000), rest)
                    }
                    None => (None, l),
                };
                match rest.split_once(": ") {
                    Some((who, text)) if who.len() < 20 => (ms, Some(who), text),
                    _ => (ms, None, rest),
                }
            })
            .collect()
    }

    #[test]
    fn test_transcripts_parse_times() {
        assert_eq!(parse_test_transcript("[01:05] You: hi
plain"), vec![(Some(65_000), Some("You"), "hi"), (None, None, "plain")]);
    }

    /// Needs the model: SA_SUMMARY_MODEL=<path to gguf>. Prints a parent email and a rewrite.
    #[test]
    #[ignore]
    fn integration_email() {
        let model = std::env::var("SA_SUMMARY_MODEL").expect("SA_SUMMARY_MODEL");
        let s = Summarizer::load(Path::new(&model), 4).unwrap();
        let cancel = AtomicBool::new(false);
        let points = [
            "Mia moves to the green reading group from next week",
            "Mia will bring a reading log home each Friday",
            "Parents to read with Mia for 15 minutes each night",
        ];
        for a in [email::Audience::Parent, email::Audience::Colleague] {
            let t = std::time::Instant::now();
            let raw = s.write(&email::draft_prompt(&points, a, Some("Mia")), 350, 0.2, &cancel).unwrap();
            let bullets = email::clean_body(&raw);
            let body = email::discussed_body(a, Some("Mia"), &bullets);
            println!("--- {a:?} {:.1}s\n{}", t.elapsed().as_secs_f32(), email::assemble(email::greeting(a), &body, email::SIGN_OFF));
            assert!(!bullets.is_empty());
        }
        let minutes = "## Overview\nThe team met to talk about Mia's reading, they agreed it is going good.\n\n## Decisions\n- Mia moves to green group next week\n\n## Action items\n- Ms Lee send reading log by Friday";
        for tool in [email::Tool::Clarity, email::Tool::Shorten, email::Tool::Formal] {
            let t = std::time::Instant::now();
            let out = s.write(&email::summary_tool_prompt(tool, minutes), 900, 0.2, &cancel).unwrap();
            let kept = email::check_summary_rewrite(minutes, &out);
            println!("--- summary {tool:?} {:.1}s kept layout: {}\n{out}", t.elapsed().as_secs_f32(), kept.is_some());
        }
    }

    /// Needs the model: SA_SUMMARY_MODEL=<path to gguf>, SA_MINUTES=<minutes .md>, SA_LANGS=fr,it. Prints each
    /// translation and whether it kept the layout.
    #[test]
    #[ignore]
    fn integration_translate() {
        let model = std::env::var("SA_SUMMARY_MODEL").expect("SA_SUMMARY_MODEL");
        let md = std::fs::read_to_string(std::env::var("SA_MINUTES").expect("SA_MINUTES")).unwrap();
        let s = Summarizer::load(Path::new(&model), 4).unwrap();
        let (minutes, notes) = languages::split_notes(&md);
        for lang in std::env::var("SA_LANGS").unwrap_or_else(|_| "fr".into()).split(',') {
            let t = std::time::Instant::now();
            let raw = s.write(&languages::translate_prompt(lang, &minutes).unwrap(), 4000, 0.2, &AtomicBool::new(false)).unwrap();
            match languages::finish_translation(lang, &minutes, &notes, &raw) {
                Some(out) => println!("--- {lang} {:.0}s kept layout\n{out}", t.elapsed().as_secs_f32()),
                None => println!("--- {lang} {:.0}s LAYOUT LOST\n{raw}", t.elapsed().as_secs_f32()),
            }
        }
    }

    /// Needs the model: SA_SUMMARY_MODEL=<path to gguf>. Asks two questions about a small meeting:
    /// one answerable (must cite a real source) and one not (must say it couldn't find it).
    #[test]
    #[ignore]
    fn integration_ask() {
        let model = std::env::var("SA_SUMMARY_MODEL").expect("SA_SUMMARY_MODEL");
        let s = Summarizer::load(Path::new(&model), 4).unwrap();
        let cancel = AtomicBool::new(false);
        let lines = [
            (0, "You", "Okay, first item is the Year 7 museum excursion."),
            (6_000, "Others", "The bus company confirmed Friday the 14th, leaving at 9 am."),
            (14_000, "Others", "We still need two more staff to supervise."),
            (21_000, "You", "Priya said she can come, so we need one more."),
            (30_000, "Others", "Next, reports are due to the office by the 28th."),
        ];
        let material = ask::Material {
            meeting_id: "m1",
            label: "Staff meeting (Tue 24 Nov)",
            lines: lines.iter().map(|&(ms, who, text)| ask::Line { start_ms: ms, speaker: Some(who), text }).collect(),
            notes: Some("Ask the office about permission notes for the excursion"),
            summary: None,
        };
        for q in ["When is the museum excursion and who is supervising?", "What did we decide about the canteen roster?"] {
            let sources = ask::select(ask::passages(&material), q, ask::BUDGET_CHARS);
            let t = std::time::Instant::now();
            let raw = s.write(&ask::prompt(q, &sources), ask::ANSWER_MAX_TOKENS, 0.2, &cancel).unwrap();
            let answer = ask::clean_answer(&raw, sources.len());
            println!("--- {q} ({:.1}s, {} sources)\n{answer}\ncited: {:?}", t.elapsed().as_secs_f32(), sources.len(), ask::cited(&answer, sources.len()));
        }
    }

    /// Cancel stops loading and writing quickly. SA_SUMMARY_MODEL=model.gguf SA_MINUTES=transcript.txt
    #[test]
    #[ignore]
    fn integration_cancel_is_quick() {
        use std::sync::Arc;
        let model = std::env::var("SA_SUMMARY_MODEL").expect("SA_SUMMARY_MODEL");
        let cancel_after = |secs: u64| {
            let cancel = Arc::new(AtomicBool::new(false));
            let c = Arc::clone(&cancel);
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(secs));
                c.store(true, Ordering::SeqCst);
            });
            cancel
        };
        // While loading.
        let t = std::time::Instant::now();
        let r = Summarizer::load_unless_cancelled(Path::new(&model), 4, cancel_after(1));
        println!("cancel while loading: stopped after {:.1}s, cancelled: {}", t.elapsed().as_secs_f32(), r.as_ref().err().is_some_and(|e| e.to_string() == CANCELLED));
        // While reading and writing.
        let s = Summarizer::load(Path::new(&model), 4).unwrap();
        let text = std::fs::read_to_string(std::env::var("SA_MINUTES").expect("SA_MINUTES")).unwrap();
        let lines: Vec<prepare::Line> = text.lines().filter(|l| !l.trim().is_empty()).map(|l| prepare::Line { start_ms: None, speaker: None, text: l }).collect();
        for secs in [5, 40] {
            let cancel = cancel_after(secs);
            let t = std::time::Instant::now();
            let r = s.summarize("Staff meeting", &lines, None, None, &cancel, &mut |_| {});
            let late = t.elapsed().as_secs_f32() - secs as f32;
            println!("cancel after {secs}s: stopped {late:.1}s later, cancelled: {}", r.err().is_some_and(|e| e.to_string() == CANCELLED));
        }
    }

    /// Prompt experiments: runs every *.prompt file in SA_PROMPTS and writes *.out next to it.
    #[test]
    #[ignore]
    fn integration_prompts() {
        let s = Summarizer::load(Path::new(&std::env::var("SA_SUMMARY_MODEL").expect("SA_SUMMARY_MODEL")), 4).unwrap();
        let max_new = std::env::var("SA_MAX_NEW").ok().and_then(|v| v.parse().ok()).unwrap_or(600);
        let mut files: Vec<PathBuf> = std::fs::read_dir(std::env::var("SA_PROMPTS").expect("SA_PROMPTS"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "prompt"))
            .collect();
        files.sort();
        for f in files {
            let t = std::time::Instant::now();
            // Several questions in one conversation are separated by a line "===".
            let text = std::fs::read_to_string(&f).unwrap();
            let turns: Vec<&str> = text.split("\n===\n").collect();
            let mut chat = s.chat(s.count_tokens(&text) + turns.len() * (CHAT_TURN_TOKENS + max_new)).unwrap();
            let mut out = Vec::new();
            for q in turns {
                let (a, cut) = chat.say(q, max_new, 0.1, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
                println!("{} {:.0}s cut={cut}", f.file_name().unwrap().to_string_lossy(), t.elapsed().as_secs_f32());
                out.push(a);
            }
            std::fs::write(f.with_extension("out"), out.join("\n\n===\n\n")).unwrap();
        }
    }

    /// Experimental evidence-row minutes. Needs SA_SUMMARY_MODEL, SA_TRANSCRIPT ("[mm:ss] Speaker: text"
    /// lines), optional SA_NOTES. Prints the raw rows, the checks and the rendered minutes.
    #[test]
    #[ignore]
    fn integration_evidence() {
        let model = std::env::var("SA_SUMMARY_MODEL").expect("SA_SUMMARY_MODEL");
        let raw_t = std::fs::read_to_string(std::env::var("SA_TRANSCRIPT").expect("SA_TRANSCRIPT")).unwrap();
        let notes = std::env::var("SA_NOTES").ok().map(|p| std::fs::read_to_string(p).unwrap());
        let parsed = parse_test_transcript(&raw_t);
        let lines: Vec<prepare::Line> = parsed.iter().map(|&(start_ms, speaker, text)| prepare::Line { start_ms, speaker, text }).collect();
        let t = std::time::Instant::now();
        let s = Summarizer::load(Path::new(&model), 4).unwrap();
        let title = std::env::var("SA_TITLE").unwrap_or("Staff meeting".into());
        let (md, checked, raw) = s.minutes_by_evidence(&title, &lines, notes.as_deref(), &AtomicBool::new(false)).unwrap();
        println!("--- raw model output\n{raw}\n--- checks");
        for c in &checked {
            println!("[{}] {} {:?} -> {}", c.row.kind, c.row.cite, c.row.text, c.problem.as_deref().unwrap_or("ok"));
        }
        println!("--- {:.1}s\n{md}", t.elapsed().as_secs_f32());
    }

    /// Writes the minutes of every "<name>@<template>.txt" in SA_MEETINGS to a .md next to it
    /// (made-up meetings: scripts/minutes-eval/holdout.py).
    #[test]
    #[ignore]
    fn integration_minutes() {
        let s = Summarizer::load(Path::new(&std::env::var("SA_SUMMARY_MODEL").expect("SA_SUMMARY_MODEL")), 4).unwrap();
        let mut files: Vec<PathBuf> = std::fs::read_dir(std::env::var("SA_MEETINGS").expect("SA_MEETINGS"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "txt"))
            .collect();
        files.sort();
        for f in files {
            let raw = std::fs::read_to_string(&f).unwrap();
            let parsed = parse_test_transcript(&raw);
            let lines: Vec<prepare::Line> = parsed.iter().map(|&(start_ms, speaker, text)| prepare::Line { start_ms, speaker, text }).collect();
            let name = f.file_stem().unwrap().to_string_lossy().into_owned();
            let template = name.split_once('@').map(|(_, t)| t);
            let estimate = estimate::plan(sections::text_of(&sections::source_lines(&lines)).len(), estimate::Speed::default());
            let t = std::time::Instant::now();
            let mut last = (0, 0);
            let md = s
                .summarize("Meeting", &lines, None, template, &AtomicBool::new(false), &mut |p| {
                    assert!(p.done >= last.0, "progress never goes back");
                    last = (p.done, p.parts.max(last.1));
                })
                .unwrap();
            assert_eq!(last.0, 1000);
            println!("{name}: {:.0}s, {} parts, estimated {estimate:?}", t.elapsed().as_secs_f32(), last.1);
            assert!(md.contains(sections::ACTIONS_HEADING));
            std::fs::write(f.with_extension("md"), md).unwrap();
        }
        println!("measured speed: {:?}", s.measured_speed());
    }
}
