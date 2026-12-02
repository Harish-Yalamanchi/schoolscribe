# Privacy & security

SchoolScribe handles recordings of school meetings, which can include pupils' names and sensitive
matters. It is designed so that this information stays on the computer it was recorded on.

## What SchoolScribe does and doesn't do

- **On-device only.** Speech-to-text, speaker separation and the AI that writes minutes, emails and
  answers all run locally. Recordings, transcripts, notes and minutes are never uploaded.
- **Network use** is limited to one-off downloads of the AI models from GitHub (and Hugging Face for the optional Qwen model), started by the app.
  There are no accounts, analytics, crash reports or telemetry. An automated test
  (`cargo test -p schoolscribe privacy`) fails if new network addresses or HTTP clients appear.
- **Never records by itself.** Every recording starts only after the teacher confirms the
  "let everyone know" notice.
- **Automatic deletion** of meetings and their audio 21 days after recording. Files are deleted only
  inside SchoolScribe's own recordings folder, and links are never followed.
- **Emails are copy-only.** SchoolScribe never sends anything.

Where data is kept:

| | Windows | Mac |
|---|---|---|
| Meetings database, settings, models | `%APPDATA%\com.summaryai.app\` | `~/Library/Application Support/com.summaryai.app/` |
| Audio recordings | `%USERPROFILE%\summaryai-recordings\` | `~/summaryai-recordings/` |

(The folder names keep the app's earlier name so that upgrades keep everyone's data.)

## Reporting a security or privacy problem

Please **don't** open a public issue for security or privacy problems. Instead, contact the
maintainer privately through their GitHub profile ([@Harish-Yalamanchi](https://github.com/Harish-Yalamanchi)),
or use the **"Report a vulnerability"** button on the repository's **Security** tab where it is
available. Include what you saw, the steps to reproduce it, and the SchoolScribe version
(Settings, bottom of the page).

Only the latest release receives fixes.
