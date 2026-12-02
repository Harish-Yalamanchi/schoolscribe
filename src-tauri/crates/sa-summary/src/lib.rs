//! SchoolScribe local meeting summaries: llama.cpp (via llama-cpp-2) running Gemma 4 E2B on the CPU.
//!
//! Light on the laptop: the model is loaded only for a summary and dropped afterwards (the caller
//! owns `Summarizer`), thread count is capped by the caller, and long transcripts are summarised in
//! chunks so the context (and its memory) stays small.

pub mod ask;
pub mod prepare;
pub mod evidence;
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
const N_CTX: u32 = 8192;
const N_BATCH: usize = 256; // smaller batches = smaller compute buffers (less RAM)
const MAX_NEW_TOKENS: usize = 800;
/// Lower temperature for the final minutes: steadier, closer to the material.
const MINUTES_TEMPERATURE: f32 = 0.2;
/// Transcript tokens that fit in one pass next to the prompt and the answer.
const SINGLE_PASS_TOKENS: usize = 5500;
const CHUNK_TOKENS: usize = 3500;
const NOTES_MAX_TOKENS: usize = 250;
/// The teacher's typed notes sent with the final pass (longer notes are cut, with a marker).
const TEACHER_NOTES_MAX_TOKENS: usize = 1000;

pub fn model_path(app_data: &Path) -> PathBuf {
    app_data.join("models").join("summary").join(MODEL_FILE)
}

pub const QWEN_MODEL_FILE: &str = "Qwen3.5-4B-Q4_K_M.gguf";

/// The models that can do SchoolScribe's writing (minutes, emails, Ask, summary tools). Chosen in
/// Settings; Gemma is the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WritingModel {
    #[default]
    Gemma,
    Qwen,
}

impl WritingModel {
    pub fn file(self) -> &'static str {
        match self {
            WritingModel::Gemma => MODEL_FILE,
            WritingModel::Qwen => QWEN_MODEL_FILE,
        }
    }

    pub fn path(self, app_data: &Path) -> PathBuf {
        app_data.join("models").join("summary").join(self.file())
    }

    /// Short name shown to people ("Written by Gemma 4 E2B").
    pub fn display(self) -> &'static str {
        match self {
            WritingModel::Gemma => "Gemma 4 E2B",
            WritingModel::Qwen => "Qwen3.5 4B",
        }
    }

    pub fn download_spec(self) -> &'static download::ModelSpec {
        match self {
            WritingModel::Gemma => &download::GEMMA,
            WritingModel::Qwen => &download::QWEN,
        }
    }
}

/// What to show for the model stored with a summary: a model file name, or "edited".
pub fn written_by(stored: &str) -> String {
    match stored {
        "edited" => "Edited by you".to_string(),
        f if f == MODEL_FILE => format!("Written by {}", WritingModel::Gemma.display()),
        f if f == QWEN_MODEL_FILE => format!("Written by {}", WritingModel::Qwen.display()),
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
    kind: WritingModel,
}

impl Summarizer {
    pub fn load(model_path: &Path, threads: i32) -> anyhow::Result<Self> {
        if !model_path.is_file() {
            bail!("The summary model isn't installed ({}).", model_path.display());
        }
        let model = LlamaModel::load_from_file(backend()?, model_path, &LlamaModelParams::default())
            .context("The summary model file is missing or damaged")?;
        let name = model_path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let kind = if name.starts_with("Qwen") { WritingModel::Qwen } else { WritingModel::Gemma };
        Ok(Self { model, threads: threads.clamp(1, 4), kind })
    }

    /// Which model this is.
    pub fn kind(&self) -> WritingModel {
        self.kind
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
        let chunked = count(transcript) > SINGLE_PASS_TOKENS;
        let source = if !chunked {
            transcript.to_string()
        } else {
            let chunks = split_by_tokens(transcript, CHUNK_TOKENS, &count);
            let total = chunks.len() as u32;
            let mut notes = Vec::new();
            for (i, chunk) in chunks.iter().enumerate() {
                on_progress(Progress { stage: "reading".into(), done: i as u32, total });
                let prompt = notes_prompt(title, chunk, i + 1, chunks.len());
                notes.push(self.generate(&prompt, NOTES_MAX_TOKENS, cancel)?);
            }
            on_progress(Progress { stage: "reading".into(), done: total, total });
            let mut joined = strip_part_labels(&notes.join("\n"));
            // Very long meetings: condense the notes again until they fit one final pass.
            let mut rounds = 0;
            while count(&joined) > SINGLE_PASS_TOKENS && rounds < 3 {
                rounds += 1;
                let parts = split_by_tokens(&joined, CHUNK_TOKENS, &count);
                let n = parts.len();
                let mut condensed = Vec::new();
                for (i, p) in parts.iter().enumerate() {
                    condensed.push(self.generate(&notes_prompt(title, p, i + 1, n), NOTES_MAX_TOKENS, cancel)?);
                }
                joined = strip_part_labels(&condensed.join("\n"));
            }
            joined
        };
        on_progress(Progress { stage: "writing".into(), done: 0, total: 1 });
        let prompt = summary_prompt(title, &source, chunked, notes.as_deref(), templates::by_id(template));
        let out = self.generate_with(&prompt, MAX_NEW_TOKENS, MINUTES_TEMPERATURE, cancel)?;
        on_progress(Progress { stage: "writing".into(), done: 1, total: 1 });
        Ok(from_first_section(&out, template))
    }

    /// llama.cpp's built-in (non-Jinja) template formatter doesn't know Gemma 4's markers, so fall
    /// back to Gemma 4's documented turn format (`<|turn>role\n…<turn|>`) when it fails.
    fn format_prompt(&self, user_text: &str) -> anyhow::Result<String> {
        if self.kind == WritingModel::Qwen {
            // Our own ChatML with an empty thinking block, exactly what Qwen's template produces with
            // thinking switched off: it answers straight away instead of reasoning at length first.
            return Ok(qwen_prompt(user_text));
        }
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
        let prompt = self.format_prompt(user_text)?;
        let vocab = self.model.vocab();
        // The template usually starts with <bos>; only add it ourselves if it doesn't.
        let add_bos = !prompt.starts_with("<bos>");
        let tokens = vocab.tokenize(prompt.as_bytes(), add_bos, true);
        if tokens.len() + max_new > N_CTX as usize {
            bail!("This part of the transcript is too long for the summary model ({} tokens).", tokens.len());
        }

        let params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(N_CTX))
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
        }

        let mut sampler = LlamaSampler::chain_simple([
            LlamaSampler::top_k(40),
            LlamaSampler::top_p(0.9, 1),
            LlamaSampler::temp(temperature),
            LlamaSampler::dist(42),
        ]);
        let mut out = Vec::new();
        let mut pos = tokens.len() as i32;
        let mut logits_idx = batch.n_tokens() - 1;
        for _ in 0..max_new {
            if cancel.load(Ordering::Relaxed) {
                bail!("Summary cancelled.");
            }
            let tok = sampler.sample(&ctx, logits_idx);
            if vocab.is_eog(tok) {
                break;
            }
            out.push(tok);
            batch.clear();
            batch.add(tok, pos, &[0], true)?;
            ctx.decode(&mut batch).context("The summary model failed while writing")?;
            pos += 1;
            logits_idx = 0;
        }
        let text = String::from_utf8_lossy(&vocab.detokenize(&out, true, false)).into_owned();
        Ok(clean_output(&text))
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

fn summary_prompt(title: &str, source: &str, chunked: bool, notes: Option<&str>, template: &templates::Template) -> String {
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
        ("Facts taken from the transcript, in meeting order", source.to_string())
    } else {
        ("Transcript (\"speaker: what they said\")", source.to_string())
    };
    format!(
        "{RULES}\n{MESSY}\n{SPEAKERS}{anchor}\n{note}\nThis is a {kind}. Write the minutes for the meeting \"{title}\" in \
Markdown. Write only these headings, in this order, with no title or other heading before the first one:\n{sections}\n\
{teacher_notes}{label}:\n---\n{source}\n---",
        kind = template.name.to_lowercase(),
        sections = template.sections_prompt(),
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
List what was discussed as short factual bullets: topics, decisions, and action items (who, what, by when). \
Skip anything unclear. At most 8 bullets. No headings, no introduction, and don't mention sections or parts.\n\
---\n{chunk}\n---"
    )
}

/// Keeps the minutes from the first expected section heading on (drops a title line the model
/// sometimes adds, such as "## Staff meeting").
fn from_first_section(markdown: &str, template: Option<&str>) -> String {
    let first = format!("## {}", templates::by_id(template).sections[0].0);
    match markdown.find(&first) {
        Some(i) => markdown[i..].trim().to_string(),
        None => markdown.trim().to_string(),
    }
}

/// Qwen3.5 chat format with thinking off (an empty <think> block after the assistant turn starts).
fn qwen_prompt(user_text: &str) -> String {
    format!("<|im_start|>user\n{user_text}<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n")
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
        let p = summary_prompt("Staff", "You: hello", false, Some("Ask Priya about buses"), t);
        assert!(p.contains("Ask Priya about buses") && p.contains("You: hello"));
        assert!(p.contains("main source") && p.find("Ask Priya").unwrap() < p.find("You: hello").unwrap(), "notes come first");
        assert!(p.contains("messy"), "says the transcript is noisy");
        let p = summary_prompt("Staff", "You: hello", false, None, t);
        assert!(!p.contains("Teacher's notes") && !p.contains("main source"));
        let p = summary_prompt("Staff", "- bus booked", true, None, t);
        assert!(p.contains("Facts taken from the transcript"));
        let p = summary_prompt("Staff", "", false, Some("Only notes"), t);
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
    fn writing_models_and_written_by() {
        assert_eq!(written_by(MODEL_FILE), "Written by Gemma 4 E2B");
        assert_eq!(written_by(QWEN_MODEL_FILE), "Written by Qwen3.5 4B");
        assert_eq!(written_by("edited"), "Edited by you");
        assert_eq!(WritingModel::default(), WritingModel::Gemma);
        assert_eq!(WritingModel::Qwen.download_spec().file, QWEN_MODEL_FILE);
        assert!(WritingModel::Qwen.path(Path::new("C:/data")).ends_with("models/summary/Qwen3.5-4B-Q4_K_M.gguf"));
        // Thinking off: the assistant turn starts with an empty think block.
        assert!(qwen_prompt("Hi").ends_with("<|im_start|>assistant\n<think>\n\n</think>\n\n"));
        assert!(qwen_prompt("Hi").starts_with("<|im_start|>user\nHi<|im_end|>"));
    }

    #[test]
    fn leading_title_is_dropped() {
        assert_eq!(from_first_section("## Staff meeting

## Overview
Hi", None), "## Overview
Hi");
        assert_eq!(from_first_section("No headings at all", None), "No headings at all");
    }

    #[test]
    fn staff_template_says_what_each_section_holds() {
        let t = templates::by_id(Some("staff"));
        let p = t.sections_prompt();
        assert!(p.contains("**bold**") && p.contains("keep days, dates"));
        assert!(p.contains("\"I think\"") && p.contains("also stay in Action items"));
        assert!(p.contains("Name a person only if the task was given to them"));
        assert!(templates::by_id(Some("parent-teacher")).sections_prompt().contains("**School** or **Family**"));
        assert!(summary_prompt("Staff", "You: hi", false, None, t).contains("\"Speaker 3\" are voices"));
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
        let parsed: Vec<(Option<&str>, &str)> = raw_t
            .lines()
            .map(|l| l.split_once("] ").map_or(l, |(_, rest)| rest))
            .map(|l| match l.split_once(": ") {
                Some((who, text)) if who.len() < 20 => (Some(who), text),
                _ => (None, l),
            })
            .collect();
        let lines: Vec<prepare::Line> = parsed.iter().map(|&(speaker, text)| prepare::Line { speaker, text }).collect();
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
        let parsed: Vec<(Option<&str>, &str)> = raw
            .lines()
            .map(|l| l.split_once("] ").map_or(l, |(_, rest)| rest))
            .map(|l| match l.split_once(": ") {
                Some((who, text)) if who.len() < 20 => (Some(who), text),
                _ => (None, l),
            })
            .collect();
        let lines: Vec<prepare::Line> = parsed.iter().map(|&(speaker, text)| prepare::Line { speaker, text }).collect();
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
        assert!(out.contains("## Overview"));
    }
}
