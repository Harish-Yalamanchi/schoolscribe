# Privacy & security

SchoolScribe handles recordings of school meetings, which can include pupils' names and sensitive
matters. It is designed so that this information stays on the computer it was recorded on.

## What SchoolScribe does and doesn't do

- **On-device only.** Speech-to-text, speaker separation and the AI that writes minutes, emails and
  answers all run locally. Recordings, transcripts, notes and minutes are never uploaded.
- **Network use** is limited to one-off downloads of the AI models from GitHub, started by the app,
  and a daily check for a signed update (below). There are no accounts, analytics, crash reports or
  telemetry. An automated test (`cargo test -p schoolscribe privacy`) fails if new network addresses
  or HTTP clients appear.
- **Never records by itself.** Every recording starts only after the teacher confirms the
  "let everyone know" notice.
- **Automatic deletion** of meetings and their audio 21 days after recording. Files are deleted only
  inside SchoolScribe's own recordings folder, and links are never followed.
- **Emails are copy-only.** SchoolScribe never sends anything.

## Signed automatic updates

SchoolScribe updates itself with Tauri's official updater, so staff never reinstall by hand.

- **Signed, and checked before anything runs.** Every update is signed with an ed25519 key
  (minisign format). The matching public key is built into the app; the private key is held
  offline by the maintainer and never stored in the repository. The app refuses any update whose
  signature is missing, doesn't match the key, or was made for a different version than the one
  offered (so an old release can't be passed off as a new one), and it never installs an older or
  equal version. The signature is checked after download and again just before installing.
- **One fixed address, HTTPS only.** The app only fetches
  `https://github.com/Harish-Yalamanchi/schoolscribe/releases/latest/download/latest.json` and the
  installer it names, over HTTPS with certificate checks. No insecure or "dangerous" updater options
  are enabled; an automated test pins the address, the public key and these settings.
- **Nothing extra is sent.** A check is an ordinary download request: no identifiers, no query
  parameters, no usage data. About 2 minutes after start and then once a day.
- **You decide when.** A verified update downloads in the background and the app shows
  "Restart now · Later". It never installs by itself, and refuses to install while recording or
  writing minutes. Failed checks are only logged and retried the next day.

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
