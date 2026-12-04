//! SchoolScribe local meeting summaries: llama.cpp (via llama-cpp-2) running Gemma 4 E2B on the CPU.
//!
//! Light on the laptop: the model is loaded only for a summary and dropped afterwards (the caller
//! owns `Summarizer`), thread count is capped by the caller, and long transcripts are summarised in
//! chunks so the context (and its memory) stays small.

pub mod ask;
pub mod prepare;
pub mod estimate;
mod meter;
pub mod evidence;
pub mod minutes;
pub mod download;
pub mod email;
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

pub const MODEL_FILE: &str = "gemma-4-E2B-it-Q4_K_M.gguf";
/// The largest context any job may use. Each job gets only what it needs (prompt + answer, rounded
/// up to `CTX_STEP`), because llama.cpp reserves memory for the whole window: short meetings,
/// emails and Ask answers stay as light as before; only long meetings use the larger window.
const N_CTX_MAX: usize = 16_384;
const CTX_STEP: usize = 1024;
/// Context size of a typical short job (used to tell when a meeting needs more memory).
pub(crate) const SMALL_CTX: usize = 8192;
const N_BATCH: usize = 256; // smaller batches = smaller compute buffers (less RAM)
/// Room for the final minutes (long staff meetings were being cut off at 800).
pub(crate) const MAX_NEW_TOKENS: usize = 1400;
/// The final prompt must fit in the context next to MAX_NEW_TOKENS (with a margin for the chat
/// markers); longer material is condensed first.
pub(crate) const FINAL_INPUT_TOKENS: usize = 14_500;
const _: () = assert!(FINAL_INPUT_TOKENS + MAX_NEW_TOKENS + 200 <= N_CTX_MAX);
/// Lower temperature for the final minutes: steadier, closer to the material.
const MINUTES_TEMPERATURE: f32 = 0.2;
/// Transcript tokens read in one pass (most 1–2 hour meetings); longer ones are chunked.
pub(crate) const SINGLE_PASS_TOKENS: usize = 13_400;
pub(crate) const CHUNK_TOKENS: usize = 3500;
pub(crate) const NOTES_MAX_TOKENS: usize = 300; // 8 tagged bullets
/// The teacher's typed notes sent with the final pass (longer notes are cut, with a marker).
pub(crate) const TEACHER_NOTES_MAX_TOKENS: usize = 1000;

/// Context for a job: prompt + answer + a small margin, rounded up, never above `N_CTX_MAX`.
/// None when it can't fit at all.
fn ctx_size(prompt_tokens: usize, max_new: usize) -> Option<usize> {
    let need = prompt_tokens + max_new + 64;
    (need <= N_CTX_MAX).then(|| need.div_ceil(CTX_STEP) * CTX_STEP).map(|n| n.min(N_CTX_MAX))
}

pub fn model_path(app_data: &Path) -> PathBuf {
    app_data.join("models").join("summary").join(MODEL_FILE)
}

/// Shown to people: "Written by Gemma 4 E2B".
pub const MODEL_DISPLAY: &str = "Gemma 4 E2B";

/// Summaries written by an earlier version with the optional Qwen model keep their label.
const OLD_QWEN_FILE: &str = "Qwen3.5-4B-Q4_K_M.gguf";

/// What to show for the model stored with a summary: a model file name, or "edited".
pub fn written_by(stored: &str) -> String {
    match stored {
        "edited" => "Edited by you".to_string(),
        f if f == MODEL_FILE => format!("Written by {MODEL_DISPLAY}"),
        f if f == OLD_QWEN_FILE => "Written by Qwen3.5 4B".to_string(),
        other => format!("Written by {other}"),
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// "loading" | "reading" | "writing"
    pub stage: String,
    pub done: u32,
    pub total: u32,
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

/// Rough length of finished minutes, in tokens (for the progress bar).
const TYPICAL_MINUTES_TOKENS: usize = 900;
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
        if !model_path.is_file() {
            bail!("The summary model isn't installed ({}).", model_path.display());
        }
        let model = LlamaModel::load_from_file(backend()?, model_path, &LlamaModelParams::default())
            .context("The summary model file is missing or damaged")?;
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

    /// Markdown summary from the transcript plus the teacher's own notes (if any). Blocking;
    /// checks `cancel` between tokens.
    pub fn summarize(
        &self,
        title: &str,
        transcript: &str,
        notes: Option<&str>,
        template: Option<&str>,
        cancel: &AtomicBool,
        on_progress: &mut dyn FnMut(Progress),
    ) -> anyhow::Result<String> {
        let transcript = transcript.trim();
        let count = |s: &str| self.count_tokens(s);
        let notes = notes.map(str::trim).filter(|n| !n.is_empty()).map(|n| cut_to_tokens(n, TEACHER_NOTES_MAX_TOKENS, &count));
        if transcript.is_empty() && notes.is_none() {
            bail!("This meeting has no transcript or notes to summarise.");
        }
        {
            // Characters per token of this transcript, for later estimates.
            let mut s = self.stats.lock().unwrap();
            s.chars += transcript.len();
            s.char_tokens += count(transcript);
        }
        let tpl = templates::by_id(template);
        // The final prompt (rules, sections, notes, source) must leave room for the whole answer.
        let fits = |source: &str, chunked: bool| {
            count(&summary_prompt(title, source, chunked, notes.as_deref(), tpl, false)) <= FINAL_INPUT_TOKENS
        };
        let chunked = count(transcript) > SINGLE_PASS_TOKENS || !fits(transcript, false);
        let mut meter_cell: Option<meter::Meter> = None;
        let mut final_pass = 0;
        let source = if !chunked {
            transcript.to_string()
        } else {
            let chunks = split_by_tokens(transcript, CHUNK_TOKENS, &count);
            let n = chunks.len();
            let note_tokens = NOTES_MAX_TOKENS * 3 / 4;
            let mut passes: Vec<meter::Pass> = chunks.iter().map(|c| meter::Pass { read: count(c) + 250, write: note_tokens }).collect();
            let final_read = (n * note_tokens).min(FINAL_INPUT_TOKENS) + 1000 + notes.as_deref().map_or(0, &count);
            passes.push(meter::Pass { read: final_read, write: TYPICAL_MINUTES_TOKENS });
            meter_cell = Some(meter::Meter::new(self.hint(), passes));
            let m = meter_cell.as_mut().unwrap();
            let mut facts = Vec::new();
            for (i, chunk) in chunks.iter().enumerate() {
                let mut step = |r: usize, w: usize| on_progress(Progress { stage: "reading".into(), done: m.at(i, r, w), total: 1000 });
                step(0, 0);
                let (raw, _) = self.generate_full(&notes_prompt(title, chunk, i + 1, n), NOTES_MAX_TOKENS, 0.3, cancel, &mut step)?;
                facts.extend(minutes::parse_notes(&strip_part_labels(&raw), chunk));
            }
            final_pass = n;
            // Very long meetings: condense the notes again until the final prompt fits.
            let mut rounds = 0;
            while !fits(&minutes::routed(&facts), true) && rounds < 3 {
                rounds += 1;
                let joined = minutes::tagged_text(&facts);
                let mut condensed = Vec::new();
                for part in split_by_tokens(&joined, CHUNK_TOKENS, &count) {
                    let raw = self.generate(&condense_prompt(title, &part), NOTES_MAX_TOKENS, cancel)?;
                    condensed.extend(minutes::parse_notes(&strip_part_labels(&raw), &part));
                }
                facts = condensed;
            }
            let routed = minutes::routed(&facts);
            if fits(&routed, true) {
                routed
            } else {
                // Still too long after condensing: keep what fits rather than overflow the context.
                let room = FINAL_INPUT_TOKENS.saturating_sub(count(&summary_prompt(title, "", true, notes.as_deref(), tpl, false)));
                cut_to_tokens(&routed, room.saturating_sub(16), &count)
            }
        };
        let mut meter = meter_cell.unwrap_or_else(|| {
            let read = count(&summary_prompt(title, &source, chunked, notes.as_deref(), tpl, false));
            meter::Meter::new(self.hint(), vec![meter::Pass { read, write: TYPICAL_MINUTES_TOKENS }])
        });
        let mut attempt = 0;
        let (out, cut_short) = minutes::write_with_retry(|tight| {
            // A retry after a cut-off holds the bar (its pass is past the plan).
            let pass = final_pass + attempt;
            attempt += 1;
            let mut step = |r: usize, w: usize| {
                let stage = if w == 0 { "reading" } else { "writing" };
                on_progress(Progress { stage: stage.into(), done: meter.at(pass, r, w), total: 1000 });
            };
            step(0, 0);
            let prompt = summary_prompt(title, &source, chunked, notes.as_deref(), tpl, tight);
            self.generate_full(&prompt, MAX_NEW_TOKENS, MINUTES_TEMPERATURE, cancel, &mut step)
        })?;
        on_progress(Progress { stage: "writing".into(), done: 1000, total: 1000 });
        Ok(minutes::finish(&out, cut_short, tpl))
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

    fn generate(&self, user_text: &str, max_new: usize, cancel: &AtomicBool) -> anyhow::Result<String> {
        self.generate_with(user_text, max_new, 0.3, cancel)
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
            on_progress(Progress { stage: stage.into(), done: meter.at(0, r, w), total: 1000 });
        };
        step(0, 0);
        let out = self.generate_full(user_text, max_new, temperature, cancel, &mut step)?.0;
        on_progress(Progress { stage: "writing".into(), done: 1000, total: 1000 });
        Ok(out)
    }

    /// The text, and whether generation stopped because it reached `max_new` tokens (cut short)
    /// rather than at the model's own end of turn.
    /// `on_step(read, written)`: called after each batch of the prompt is read and every
    /// `PROGRESS_EVERY` written tokens.
    fn generate_full(
        &self,
        user_text: &str,
        max_new: usize,
        temperature: f32,
        cancel: &AtomicBool,
        on_step: &mut dyn FnMut(usize, usize),
    ) -> anyhow::Result<(String, bool)> {
        let prompt = self.format_prompt(user_text)?;
        let vocab = self.model.vocab();
        // The template usually starts with <bos>; only add it ourselves if it doesn't.
        let add_bos = !prompt.starts_with("<bos>");
        let tokens = vocab.tokenize(prompt.as_bytes(), add_bos, true);
        let Some(n_ctx) = ctx_size(tokens.len(), max_new) else {
            bail!("This part of the transcript is too long for the summary model ({} tokens).", tokens.len());
        };
        let started = std::time::Instant::now();

        let params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(n_ctx as u32))
            .with_n_batch(N_BATCH as u32)
            .with_n_ubatch(128)
            .with_n_threads(self.threads)
            .with_n_threads_batch(self.threads);
        let mut ctx = self
            .model
            .new_context(backend()?, params)
            .context("Not enough memory to run the summary model")?;

        let mut batch = LlamaBatch::new(N_BATCH, 1);
        let last = tokens.len() - 1;
        for (c, chunk) in tokens.chunks(N_BATCH).enumerate() {
            batch.clear();
            for (j, &t) in chunk.iter().enumerate() {
                let pos = c * N_BATCH + j;
                batch.add(t, pos as i32, &[0], pos == last)?;
            }
            ctx.decode(&mut batch).context("The summary model failed while reading")?;
            if cancel.load(Ordering::Relaxed) {
                bail!("Summary cancelled.");
            }
            on_step((c * N_BATCH + chunk.len()).min(tokens.len()), 0);
        }

        let read_secs = started.elapsed().as_secs_f64();
        let writing = std::time::Instant::now();
        let mut sampler = LlamaSampler::chain_simple([
            LlamaSampler::top_k(40),
            LlamaSampler::top_p(0.9, 1),
            LlamaSampler::temp(temperature),
            LlamaSampler::dist(42),
        ]);
        let mut out = Vec::new();
        let mut pos = tokens.len() as i32;
        let mut logits_idx = batch.n_tokens() - 1;
        let mut hit_limit = true;
        for _ in 0..max_new {
            if cancel.load(Ordering::Relaxed) {
                bail!("Summary cancelled.");
            }
            let tok = sampler.sample(&ctx, logits_idx);
            if vocab.is_eog(tok) {
                hit_limit = false;
                break;
            }
            out.push(tok);
            if out.len() % PROGRESS_EVERY == 0 {
                on_step(tokens.len(), out.len());
            }
            batch.clear();
            batch.add(tok, pos, &[0], true)?;
            ctx.decode(&mut batch).context("The summary model failed while writing")?;
            pos += 1;
            logits_idx = 0;
        }
        {
            let mut s = self.stats.lock().unwrap();
            s.read_tokens += tokens.len();
            s.read_secs += read_secs;
            s.write_tokens += out.len();
            s.write_secs += writing.elapsed().as_secs_f64();
        }
        let text = String::from_utf8_lossy(&vocab.detokenize(&out, true, false)).into_owned();
        Ok((clean_output(&text), hit_limit))
    }
}

const RULES: &str = "You write minutes for meetings in Australian schools. Use Australian English. \
Only use facts stated in the material; never invent names, dates, diagnoses, opinions or agreement. Do not repeat \
a fact across sections, except where a section asks for it (such as confirmed tasks in Action items). If a section has \
nothing, use the fallback that section gives; otherwise write \"Not discussed.\"";

/// Said before any automatic transcript: small models do better when told the input is noisy.
/// Said for every meeting type: who "You" and "Speaker N" are.
const SPEAKERS: &str = "\"You\" is the staff member who recorded the meeting. Labels like \"Speaker 3\" are voices, not \
names: if a speaker is called by name, use the name and don't count them twice.";

const MESSY: &str = "The transcript was made automatically by speech recognition, so it is messy: some \
words are misheard and some lines are garbled or cut off. Skip anything you can't understand rather than \
guessing, and never repeat an obviously misheard phrase.";

/// Added on the retry after the minutes were cut short.
const TIGHTER: &str = "\nBe brief so the minutes fit: one short line per bullet, at most 6 bullets in any section, \
and only the most important points.";

/// `tight`: the retry after a cut-off. Decisions and Action items are written first (see
/// `minutes::writing_order`); the saved minutes are put back in the template's order.
fn summary_prompt(title: &str, source: &str, chunked: bool, notes: Option<&str>, template: &templates::Template, tight: bool) -> String {
    let note = if template.note.is_empty() { String::new() } else { format!("{}\n", template.note) };
    let (anchor, teacher_notes) = match notes {
        Some(n) => (
            "\nThe teacher's notes are the main source: they are typed by a person and spelled correctly. Use \
the transcript to add detail, and when the two differ (names, words, numbers), follow the notes.",
            format!("Teacher's notes (main source):\n---\n{n}\n---\n\n"),
        ),
        None => ("", String::new()),
    };
    let (label, source) = if source.trim().is_empty() {
        ("Transcript", "(no transcript)".to_string())
    } else if chunked {
        ("Facts taken from the transcript, grouped by kind (each group says where it may go)", source.to_string())
    } else {
        ("Transcript (\"speaker: what they said\")", source.to_string())
    };
    format!(
        "{RULES}\n{MESSY}\n{SPEAKERS}{anchor}\n{note}\nThis is a {kind}. Write the minutes for the meeting \"{title}\" in \
Markdown. Write only these headings, in this order, with no title or other heading before the first one:\n{sections}{tighter}\n\
{teacher_notes}{label}:\n---\n{source}\n---",
        kind = template.name.to_lowercase(),
        sections = minutes::writing_order(template).iter().map(|(h, i)| format!("## {h}\n({i})\n")).collect::<String>(),
        tighter = if tight { TIGHTER } else { "" },
    )
}

/// Removes "Part 2:" / "**Part 3**" / "## Part 3 of 4" label lines a model may still write, so they
/// can't leak into the minutes.
fn strip_part_labels(text: &str) -> String {
    text.lines().filter(|l| !is_part_label(l)).collect::<Vec<_>>().join("
")
}

fn is_part_label(line: &str) -> bool {
    let number = |w: &str| {
        let w = w.trim_end_matches(':');
        !w.is_empty() && w.chars().all(|c| c.is_ascii_digit())
    };
    let t = line.trim().trim_matches(|c: char| c == '*' || c == '#' || c == ':' || c.is_whitespace()).to_lowercase();
    let Some(rest) = t.strip_prefix("part ") else { return false };
    let w: Vec<&str> = rest.split_whitespace().collect();
    match w.as_slice() {
        [n] => number(n),
        [n, "of", m] => number(n) && number(m),
        _ => false,
    }
}

/// The start of `text` within `max_tokens` (cut on a line or word boundary), marked if cut.
fn cut_to_tokens(text: &str, max_tokens: usize, count: &dyn Fn(&str) -> usize) -> String {
    if count(text) <= max_tokens {
        return text.to_string();
    }
    let (mut out, mut used) = (String::new(), 0);
    for word in text.split_inclusive(char::is_whitespace) {
        used += count(word);
        if used > max_tokens {
            break;
        }
        out.push_str(word);
    }
    format!("{} […notes cut for length]", out.trim_end())
}

fn notes_prompt(title: &str, chunk: &str, part: usize, parts: usize) -> String {
    format!(
        "{MESSY}\n\nBelow is section {part} of {parts} of the transcript of the school meeting \"{title}\". \
List what was discussed as short factual bullets. Start a bullet with a tag when one fits:\n\
[agreed] something agreed or confirmed\n\
[suggested] an idea or suggestion, including anything said with \"I think\", \"maybe\", \"could\" or \"should\"\n\
[action: name] a task given to or taken on by that person; write [action: unassigned] if no one was named\n\
[question] a question left open\n\
Other facts have no tag. Only name a person who is named in the text. Include days, dates and numbers. \
Skip anything unclear. At most 8 bullets. No headings, no introduction, and don't mention sections or parts.\n\
---\n{chunk}\n---"
    )
}

/// Condenses tagged notes when there are too many for the final pass.
fn condense_prompt(title: &str, notes: &str) -> String {
    format!(
        "These are notes from the school meeting \"{title}\". Merge related or repeated bullets into at most 8 \
short bullets. Keep each bullet's tag ([agreed], [suggested], [action: name], [question]) exactly as it is, and \
keep bullets without a tag untagged. Keep names, days, dates and numbers. Don't add anything new. No headings and \
no introduction.\n---\n{notes}\n---"
    )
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

/// Splits on line boundaries into pieces of at most `max_tokens` (a single over-long line is its own piece).
fn split_by_tokens(text: &str, max_tokens: usize, count: &dyn Fn(&str) -> usize) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut cur = String::new();
    let mut cur_tokens = 0;
    // Break over-long lines into word groups first, so no single piece can exceed the budget.
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        if count(line) < max_tokens {
            lines.push(line.to_string());
            continue;
        }
        let mut piece = String::new();
        for word in line.split_whitespace() {
            if !piece.is_empty() && count(&piece) + count(word) + 1 >= max_tokens {
                lines.push(std::mem::take(&mut piece));
            }
            if !piece.is_empty() {
                piece.push(' ');
            }
            piece.push_str(word);
        }
        if !piece.is_empty() {
            lines.push(piece);
        }
    }
    for line in &lines {
        let line = line.as_str();
        let n = count(line) + 1;
        if cur_tokens + n > max_tokens && !cur.is_empty() {
            chunks.push(std::mem::take(&mut cur));
            cur_tokens = 0;
        }
        cur.push_str(line);
        cur.push('\n');
        cur_tokens += n;
    }
    if !cur.trim().is_empty() {
        chunks.push(cur);
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_on_lines_within_budget() {
        let text = (0..10).map(|i| format!("[00:{i:02}] word word word")).collect::<Vec<_>>().join("\n");
        let count = |s: &str| s.split_whitespace().count();
        let chunks = split_by_tokens(&text, 10, &count); // each line = 4 words + 1
        assert_eq!(chunks.len(), 5);
        assert!(chunks.iter().all(|c| c.lines().count() == 2));
        assert_eq!(chunks.concat().lines().count(), 10);
    }

    #[test]
    fn teacher_notes_go_into_the_prompt_and_are_capped() {
        let t = templates::by_id(None);
        let p = summary_prompt("Staff", "You: hello", false, Some("Ask Priya about buses"), t, false);
        assert!(p.contains("Ask Priya about buses") && p.contains("You: hello"));
        assert!(p.contains("main source") && p.find("Ask Priya").unwrap() < p.find("You: hello").unwrap(), "notes come first");
        assert!(p.contains("messy"), "says the transcript is noisy");
        let p = summary_prompt("Staff", "You: hello", false, None, t, false);
        assert!(!p.contains("Teacher's notes") && !p.contains("main source"));
        let p = summary_prompt("Staff", "- bus booked", true, None, t, false);
        assert!(p.contains("Facts taken from the transcript"));
        let p = summary_prompt("Staff", "", false, Some("Only notes"), t, false);
        assert!(p.contains("(no transcript)") && p.contains("Only notes"));
        let count = |s: &str| s.split_whitespace().count();
        assert_eq!(cut_to_tokens("one two three", 5, &count), "one two three");
        assert_eq!(cut_to_tokens("one two three four", 2, &count), "one two […notes cut for length]");
    }

    #[test]
    fn part_labels_never_reach_the_final_pass() {
        let joined = "Part 1:\n- Bus booked for Friday\n**Part 2**\n- Reports due 28th\n## Part 3 of 4\n- Party is part 2 of the plan";
        let out = strip_part_labels(joined);
        assert_eq!(out, "- Bus booked for Friday\n- Reports due 28th\n- Party is part 2 of the plan");
        let n = notes_prompt("Staff", "You: hi", 2, 3);
        assert!(n.contains("At most 8 bullets") && n.contains("Skip anything unclear"));
    }

    #[test]
    fn written_by_labels() {
        assert_eq!(written_by(MODEL_FILE), "Written by Gemma 4 E2B");
        assert_eq!(written_by(OLD_QWEN_FILE), "Written by Qwen3.5 4B");
        assert_eq!(written_by("edited"), "Edited by you");
    }

    #[test]
    fn context_is_sized_per_job() {
        // An email or short meeting stays small; the window grows only as needed, up to 16k.
        assert_eq!(ctx_size(500, 600), Some(2048));
        assert_eq!(ctx_size(5000, 1400), Some(7168));
        assert_eq!(ctx_size(12_000, 1400), Some(14_336));
        assert_eq!(ctx_size(FINAL_INPUT_TOKENS + 100, MAX_NEW_TOKENS), Some(N_CTX_MAX));
        assert_eq!(ctx_size(16_000, 1400), None);
        // The chunk passes keep small contexts.
        assert!(ctx_size(CHUNK_TOKENS + 400, NOTES_MAX_TOKENS).unwrap() <= 5120);
    }

    #[test]
    fn final_prompt_writes_decisions_first_and_tightens_on_retry() {
        let t = templates::by_id(Some("staff"));
        let p = summary_prompt("Staff", "You: hi", false, None, t, false);
        assert!(p.find("## Decisions").unwrap() < p.find("## Overview").unwrap());
        assert!(p.find("## Action items").unwrap() < p.find("## Key points").unwrap());
        assert!(!p.contains("Be brief so the minutes fit"));
        assert!(summary_prompt("Staff", "You: hi", false, None, t, true).contains("Be brief so the minutes fit"));
        assert!(t.sections_prompt().contains("At most 10 topics"));
        let n = notes_prompt("Staff", "You: hi", 1, 2);
        assert!(n.contains("[agreed]") && n.contains("[action: unassigned]") && n.contains("[question]"));
        assert!(condense_prompt("Staff", "- [agreed] x").contains("exactly as it is"));
    }

    #[test]
    fn staff_template_says_what_each_section_holds() {
        let t = templates::by_id(Some("staff"));
        let p = t.sections_prompt();
        assert!(p.contains("**bold**") && p.contains("keep days, dates"));
        assert!(p.contains("\"I think\"") && p.contains("also stay in Action items"));
        assert!(p.contains("Name a person only if the task was given to them"));
        assert!(templates::by_id(Some("parent-teacher")).sections_prompt().contains("**School** or **Family**"));
        assert!(summary_prompt("Staff", "You: hi", false, None, t, false).contains("\"Speaker 3\" are voices"));
        // Every template: meaningful guidance for every section, and real-decision wording where used.
        for t in templates::TEMPLATES {
            for (heading, guide) in t.sections {
                assert!(guide.len() >= 20, "{} / {heading}: guidance too thin", t.id);
            }
            if let Some((_, g)) = t.sections.iter().find(|(h, _)| *h == "Decisions") {
                assert!(g.contains("\"I think\""), "{}", t.id);
            }
        }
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

    /// Needs the model: SA_SUMMARY_MODEL=<path to gguf>, SA_TRANSCRIPT=<txt file>.
    #[test]
    #[ignore]
    fn integration_summarize() {
        let model = std::env::var("SA_SUMMARY_MODEL").expect("SA_SUMMARY_MODEL");
        let raw = std::fs::read_to_string(std::env::var("SA_TRANSCRIPT").expect("SA_TRANSCRIPT")).unwrap();
        // Lines like "[00:05] Speaker 2: text", prepared the way the app does it.
        let parsed = parse_test_transcript(&raw);
        let lines: Vec<prepare::Line> = parsed.iter().map(|&(start_ms, speaker, text)| prepare::Line { start_ms, speaker, text }).collect();
        let text = prepare::transcript_for_model(&lines);
        println!("raw {} chars -> prepared {} chars", raw.len(), text.len());
        let notes = std::env::var("SA_NOTES").ok().map(|p| std::fs::read_to_string(p).unwrap());
        let t = std::time::Instant::now();
        let s = Summarizer::load(Path::new(&model), 4).unwrap();
        let shown = s.format_prompt("hello").unwrap();
        println!("chat format starts: {:?}", &shown[..shown.len().min(60)]);
        let out = s
            .summarize(&std::env::var("SA_TITLE").unwrap_or("Staff meeting".into()), &text, notes.as_deref(), std::env::var("SA_TEMPLATE").ok().as_deref(), &AtomicBool::new(false), &mut |p| println!("{p:?}"))
            .unwrap();
        println!("--- {:.1}s\n{out}", t.elapsed().as_secs_f32());
        println!("measured speed: {:?}", s.measured_speed());
        println!("estimate (default speed): {:?}", estimate::plan(text.len(), notes.as_deref().map_or(0, str::len), estimate::Speed::default()));
        assert!(out.contains("## Overview"));
    }
}
