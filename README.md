<p align="center">
  <img src="src-tauri/icons/128x128.png" width="96" height="96" alt="SchoolScribe icon">
</p>

<h1 align="center">SchoolScribe</h1>

<p align="center">
  <b>Meeting notes that write themselves — and never leave your computer.</b><br>
  SchoolScribe listens to your meeting, types what people say, and writes the minutes for you.
</p>

<br>

<p align="center">
  <a href="https://github.com/Harish-Yalamanchi/schoolscribe/releases/latest/download/SchoolScribe-Windows-setup.exe"><img alt="Download for Windows" src="https://img.shields.io/badge/Download_for_Windows-0078D4?style=for-the-badge&logo=windows&logoColor=white" height="44"></a>
  &nbsp;&nbsp;
  <a href="https://github.com/Harish-Yalamanchi/schoolscribe/releases/latest/download/SchoolScribe-Mac.dmg"><img alt="Download for Mac" src="https://img.shields.io/badge/Download_for_Mac-111111?style=for-the-badge&logo=apple&logoColor=white" height="44"></a>
</p>

<p align="center">
  <sub>Latest version · Free · Windows 10 or 11 · Mac with an Apple chip (M1 or newer), macOS 14.2 or newer</sub>
</p>

<p align="center">
  <sub>Updates arrive automatically; you'll see <b>Restart now</b> when one is ready.</sub>
</p>

<br>

<table>
  <tr>
    <td width="33%"><img src="docs/screenshots/summary.jpg" alt="The minutes of a meeting"></td>
    <td width="33%"><img src="docs/screenshots/speakers.jpg" alt="The transcript, showing who said what"></td>
    <td width="33%"><img src="docs/screenshots/ask.jpg" alt="Asking a question about a meeting"></td>
  </tr>
  <tr>
    <td align="center"><b>Minutes, ready to share</b></td>
    <td align="center"><b>Who said what</b></td>
    <td align="center"><b>Ask about any meeting</b></td>
  </tr>
</table>

<p align="center"><sub>Pictures show a made-up example meeting.</sub></p>

## Getting started

### On Windows

1. Click **Download for Windows** above, then open the file when it has downloaded.
2. If a blue box says **"Windows protected your PC"**, click **More info**, then **Run anyway**.
3. Follow the installer (click **Next**, then **Install**). Then open **SchoolScribe** from the Start menu.

### On a Mac

<sub>Not sure which Mac you have? Click the Apple menu  → **About This Mac**. If it says **Chip: Apple M1**
(or M2, M3, M4), this version is for you. Macs with an "Intel" processor aren't supported yet.</sub>

1. Click **Download for Mac** above, then open the file when it has downloaded.
2. Drag **SchoolScribe** into the **Applications** folder.
3. Open **SchoolScribe** from Applications. The first time, your Mac asks *"SchoolScribe is an app
   downloaded from the internet. Are you sure you want to open it?"* — click **Open**.

<sub>SchoolScribe for Mac is signed and checked by Apple, so it opens like any other app.</sub>

### The first time you open it

SchoolScribe downloads its speech and writing tools once (about 5.5 GB). Stay on Wi-Fi and leave it open
until it's finished; this can take 15–30 minutes. After that it works without the internet.

When you record for the first time, your computer asks whether SchoolScribe may use the
**microphone**. Click **Allow**. On a Mac it also asks about **system audio**, which lets it hear the
other people on a Teams or Zoom call.

## What it does

- **Types the meeting as people speak.** On Teams or Zoom calls, it marks lines as **You** and
  **Others**.
- **Your notes, right there.** Type notes beside the live transcript; they are kept with the meeting.
- **Writes draft minutes**: a short overview, the topics that matter most, decisions, action items and
  open questions, with smaller topics listed beside them under "Also discussed". You can edit them, shorten
  them, make them more formal, or translate them into French, Italian, Spanish, German, Greek,
  Vietnamese, Chinese or Arabic. A half-hour meeting takes about 8 minutes on a typical school laptop. **AI can make mistakes, so check the minutes before you share them.**
- **Who said what.** It tells voices apart and suggests names it heard, like "Hi, I'm Priya", for you
  to confirm.
- **Ask questions** such as "What did we decide about the excursion?" about one meeting or all of them.
  Each answer shows where it came from.
- **Draft emails** to a colleague, leadership or a parent from the points you tick. It never sends
  anything; you copy the text into your own email.

## Your meetings stay private

- Everything happens **on your computer**. Recordings, transcripts and notes are never uploaded.
- No account, no sign-in, no tracking.
- Before every recording, a short **"let everyone know"** message appears for you to read out or paste
  into the call chat. A red bar shows while recording.
- Meetings and recordings are **deleted automatically after 21 days**.

More detail: [Privacy & security](SECURITY.md).

## Need help?

- **"Windows protected your PC"?** That is normal for now — follow step 2 above. (The Mac version
  doesn't show this kind of warning.)
- **The other people on a call aren't being transcribed?** Make sure **Include call audio** is ticked on
  the Record page.
- **Something else?** Ask the person who shared SchoolScribe with you.

---

<details>
<summary><b>For IT staff and developers</b></summary>

<br>

- **All versions and release notes:** [Releases](https://github.com/Harish-Yalamanchi/schoolscribe/releases) ·
  [Changelog](CHANGELOG.md)
- **Windows install:** per-user (no admin rights), to `%LOCALAPPDATA%\SchoolScribe`. Data:
  `%APPDATA%\com.summaryai.app`; recordings: `%USERPROFILE%\summaryai-recordings`. Uninstalling keeps
  data unless "Delete the application data" is ticked.
- **Network:** only one-off model downloads from GitHub and a daily check for a signed update
  (GitHub releases, HTTPS). No telemetry (checked by an automated test). See [SECURITY.md](SECURITY.md).
- **Releasing:** [docs/RELEASING.md](docs/RELEASING.md).
- **What's inside:** NVIDIA Parakeet TDT 0.6B v3 + Silero VAD via sherpa-onnx (speech to text), Google
  Gemma 4 E4B via llama.cpp (minutes, emails, answers, translations), NVIDIA TitaNet-L
  (voices), Tauri + React.
  Full list with licences: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
- **Build from source** (Rust, Node.js 22, CMake, a C/C++ compiler):

  ```powershell
  corepack enable
  pnpm install
  cd src-tauri; cargo test --workspace; cd ..
  pnpm tauri build
  ```

  The Mac app is built on GitHub: Actions → *Mac build (Apple Silicon)* → Run workflow.
- **Mac signing / notarisation:** [docs/MAC-SIGNING.md](docs/MAC-SIGNING.md)
- **Contributing:** [CONTRIBUTING.md](CONTRIBUTING.md) · Docs: [docs/](docs/README.md)
- **Licence:** SchoolScribe's own code is [MIT](LICENSE). Models and libraries keep their own licences.

[![Checks](https://github.com/Harish-Yalamanchi/schoolscribe/actions/workflows/ci.yml/badge.svg)](https://github.com/Harish-Yalamanchi/schoolscribe/actions/workflows/ci.yml)

</details>
