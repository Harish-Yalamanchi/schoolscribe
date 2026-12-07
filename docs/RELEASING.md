# Releasing SchoolScribe

Every release is signed with the updater key so installed copies can update themselves
(see [SECURITY.md](../SECURITY.md#signed-automatic-updates)). The app fetches
`https://github.com/Harish-Yalamanchi/schoolscribe/releases/latest/download/latest.json`, so the
**latest** GitHub release must always contain `latest.json` and the three fixed-name assets below.

## The updater key

- Private key: `updater.key` and its password `updater-key-password.txt`, kept offline by the
  maintainer (outside the repository). Never commit, paste or log them. If the key is lost, installed
  copies can't be updated any more: staff would have to reinstall a build with a new public key.
- Public key: `plugins.updater.pubkey` in `src-tauri/tauri.conf.json` (pinned by a unit test).
- GitHub secrets for the Mac build (repository → Settings → Secrets and variables → Actions):
  `TAURI_SIGNING_PRIVATE_KEY` (the content of `updater.key`) and
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (the password). Without them the Mac workflow still builds
  the `.dmg`, but no update files.

The build must use Tauri CLI 2.12 or newer (pinned in `package.json`): it writes the version into
each signature, which the app requires (`requireSignedVersion`).

## Steps

1. **Bump the version** in `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and `package.json`,
   and add a `CHANGELOG.md` entry. Commit and push.

2. **Windows** (on the build PC, PowerShell, from the repository root):

   ```powershell
   $env:CARGO_TARGET_DIR = "$env:USERPROFILE\summaryai-target"
   $env:TAURI_SIGNING_PRIVATE_KEY = (Get-Content -Raw "$env:USERPROFILE\schoolscribe-signing\updater.key").Trim()
   $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = (Get-Content -Raw "$env:USERPROFILE\schoolscribe-signing\updater-key-password.txt").Trim()
   pnpm tauri build
   Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY, Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD
   ```

   Output in `%USERPROFILE%\summaryai-target\release\bundle\nsis\`:
   `SchoolScribe_<version>_x64-setup.exe` and `SchoolScribe_<version>_x64-setup.exe.sig`
   (in Tauri 2 the NSIS installer itself is the update file).

3. **Mac:** GitHub → Actions → "Mac build (Apple Silicon)" → Run workflow. Download the run's
   artifact; it contains `SchoolScribe_<version>_aarch64.dmg`, `SchoolScribe.app.tar.gz` and
   `SchoolScribe.app.tar.gz.sig`. (If the `.tar.gz` is missing, the updater secrets aren't set. Leave out
   `--mac-sig` in step 5 then: Mac copies are not offered the update and need the `.dmg`.)

4. **Rename to the fixed names** (the README buttons and `latest.json` use them; renaming doesn't
   affect the signatures):

   | Built file | Upload as |
   |---|---|
   | `SchoolScribe_<version>_x64-setup.exe` | `SchoolScribe-Windows-setup.exe` |
   | `SchoolScribe_<version>_x64-setup.exe.sig` | `SchoolScribe-Windows-setup.exe.sig` |
   | `SchoolScribe_<version>_aarch64.dmg` | `SchoolScribe-Mac.dmg` |
   | `SchoolScribe.app.tar.gz` | `SchoolScribe-Mac.app.tar.gz` |
   | `SchoolScribe.app.tar.gz.sig` | `SchoolScribe-Mac.app.tar.gz.sig` |

5. **Make `latest.json`:**

   ```powershell
   node scripts/make-latest-json.mjs --version <version> --notes "One short line for staff" `
     --win-sig SchoolScribe-Windows-setup.exe.sig --mac-sig SchoolScribe-Mac.app.tar.gz.sig
   ```

   It checks the version is semver, both signatures exist, are non-empty, and were signed for this
   version, and points at `.../releases/download/v<version>/<fixed name>`.

6. **Publish** (the tag must be `v<version>`, matching the URLs in `latest.json`):

   ```powershell
   gh release create v<version> --title "SchoolScribe <version>" --notes-file notes.md `
     SchoolScribe-Windows-setup.exe SchoolScribe-Windows-setup.exe.sig `
     SchoolScribe-Mac.dmg SchoolScribe-Mac.app.tar.gz SchoolScribe-Mac.app.tar.gz.sig latest.json
   ```

   Don't mark it as a pre-release or draft: `releases/latest` only points at full releases.

7. **Check:** open
   `https://github.com/Harish-Yalamanchi/schoolscribe/releases/latest/download/latest.json` and
   confirm the new version. Installed copies pick it up within a day (or ~2 minutes after their next
   start), download in the background and show "Restart now".

## Notes

- 0.7.0 is the first version with the updater: anyone on 0.6.x installs 0.7.0 by hand once.
- Development builds (`pnpm tauri dev`) never check for updates.
- To pull a bad release, publish a newer fixed version; the updater never installs an older one.
