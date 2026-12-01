<p align="center">
  <img src="src-tauri/icons/128x128.png" width="96" height="96" alt="SchoolScribe icon">
</p>

<h1 align="center">SchoolScribe</h1>

<p align="center">
  <b>Private meeting notes for schools.</b><br>
  Records your meeting, writes the transcript as people speak, and drafts the minutes —
  all on your own computer.
</p>

<p align="center">
  <a href="https://github.com/Harish-Yalamanchi/schoolscribe/releases/latest"><img alt="Version 0.6.0" src="https://img.shields.io/badge/version-0.6.0-2f6fde"></a>
  <img alt="Windows 10/11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078d4?logo=windows&logoColor=white">
  <img alt="macOS Apple Silicon" src="https://img.shields.io/badge/macOS-Apple%20Silicon-111111?logo=apple&logoColor=white">
  <a href="LICENSE"><img alt="MIT licence" src="https://img.shields.io/badge/licence-MIT-3da639"></a>
  <a href="https://github.com/Harish-Yalamanchi/schoolscribe/actions/workflows/ci.yml"><img alt="Checks" src="https://github.com/Harish-Yalamanchi/schoolscribe/actions/workflows/ci.yml/badge.svg"></a>
</p>

<p align="center">
  <a href="https://github.com/Harish-Yalamanchi/schoolscribe/releases/latest"><b>⬇ Download the latest version</b></a>
  &nbsp;·&nbsp; <a href="#install">Install guide</a>
  &nbsp;·&nbsp; <a href="CHANGELOG.md">What's new</a>
  &nbsp;·&nbsp; <a href="SECURITY.md">Privacy &amp; security</a>
</p>

---

## Download

| Computer | File | Notes |
|---|---|---|
| **Windows 10 / 11** (64-bit) | [`SchoolScribe_0.6.0_x64-setup.exe`](https://github.com/Harish-Yalamanchi/schoolscribe/releases/download/v0.6.0/SchoolScribe_0.6.0_x64-setup.exe) | Installs just for you; no admin rights needed. |
| **Mac with Apple chip** (M1, M2, M3, M4) — macOS 14.2 or newer | [`SchoolScribe_0.6.0_aarch64.dmg`](https://github.com/Harish-Yalamanchi/schoolscribe/releases/download/v0.6.0/SchoolScribe_0.6.0_aarch64.dmg) | Not for Intel Macs. First Mac release — not yet tested on a real Mac. |

All versions: [Releases](https://github.com/Harish-Yalamanchi/schoolscribe/releases).

## What it does

<table>
  <tr>
    <td width="33%"><img src="docs/screenshots/summary.jpg" alt="Meeting summary tab"></td>
    <td width="33%"><img src="docs/screenshots/speakers.jpg" alt="Transcript with speakers and name suggestions"></td>
    <td width="33%"><img src="docs/screenshots/ask.jpg" alt="Asking a question with numbered sources"></td>
  </tr>
  <tr>
    <td align="center">Minutes written on your computer</td>
    <td align="center">Who said what</td>
    <td align="center">Ask about your meetings</td>
  </tr>
</table>

<sub>Screenshots use a made-up sample meeting.</sub>

- **Live transcript** while you talk. On Teams or Zoom calls, lines are marked **You** and **Others**, and
  your voice coming back through the laptop speakers is not written down twice.
- **Your own notes** beside the transcript while recording; they are saved with the meeting.
- **Minutes** (overview, decisions, action items) written from the transcript and your notes, with
  layouts for staff meetings, parent meetings and more. Edit them, or let SchoolScribe shorten or tidy them.
- **Speakers:** tells the voices apart (Speaker 1, 2, …) and suggests names it heard, such as
  "Hi, I'm Priya", for you to confirm.
- **Ask** questions about one meeting or all of them. Answers point to numbered sources; click one to
  jump to that moment.
- **Email drafts** from the points you tick, for a colleague, leadership or a parent. Copy only —
  SchoolScribe never sends email. Parent emails get an extra check for other children's names.

## Private by design

- Speech-to-text and the AI that writes the minutes run **on your computer**. Recordings, transcripts
  and notes never leave it.
- No account, no analytics, no telemetry. The internet is used only to download the AI models once.
- A **"let everyone know"** notice appears before every recording, ready to read out or paste into the
  call chat. A red bar shows while recording.
- Meetings and their audio are **deleted automatically after 21 days**.

## Install

**Windows**
1. Download the `.exe` and open it. If Windows SmartScreen appears, choose **More info → Run anyway**
   (the installer is not code-signed yet).
2. Open SchoolScribe. The first time, it downloads its AI models (about 3.6 GB in total).

**Mac (Apple chip)**
1. Download the `.dmg`, open it and drag **SchoolScribe** to **Applications**.
2. The first time, **right-click** SchoolScribe → **Open** (or System Settings → Privacy & Security →
   **Open Anyway**). The app is not notarised by Apple yet.
3. When you first record, allow access to the **microphone** and to **system audio** (for the other
   people on your call).

**Updating:** install the new version over the old one. Your models, meetings and settings are kept.
When uninstalling, leave **"Delete the application data"** unticked unless you want everything removed.

## What's inside

| Part | Used for | Licence |
|---|---|---|
| NVIDIA Parakeet TDT 0.6B v3 + Silero VAD (sherpa-onnx) | Speech to text | CC-BY-4.0 / MIT / Apache 2.0 |
| Google Gemma 4 E2B (llama.cpp) | Minutes, emails, answers | Apache 2.0 |
| WeSpeaker ResNet34 | Telling voices apart | CC-BY-4.0 |
| Tauri, React | The app itself | MIT / Apache 2.0 |

Full list: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## Licence

SchoolScribe's own code is released under the [MIT Licence](LICENSE). The AI models and libraries it
uses keep their own licences — see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## Build from source

Needs Rust, Node.js 22, CMake and a C/C++ compiler (Visual Studio Build Tools on Windows, Xcode on Mac).

```powershell
corepack enable          # once: provides pnpm
pnpm install
cd src-tauri; cargo test --workspace; cd ..
pnpm tauri build         # Windows: NSIS installer
```

The Mac app is built on GitHub: **Actions → Mac build (Apple Silicon) → Run workflow**; the `.dmg` is
attached to the run. Progress notes and design decisions: [docs/](docs/README.md).

## Contributing

Ideas and fixes are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md). Please report security or privacy
problems privately as described in [SECURITY.md](SECURITY.md).
