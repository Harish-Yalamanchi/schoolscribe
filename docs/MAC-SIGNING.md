# Making Macs trust SchoolScribe (signing and notarisation)

Without this, Macs say SchoolScribe "can't be opened" the first time, and each user has to click
**Open Anyway** in System Settings. With it, SchoolScribe opens like any app from the internet, with no
warnings.

Apple trusts an app when it is **signed** with a *Developer ID* certificate and **notarised**: Apple
scans it automatically and gives it a ticket. The Mac build on GitHub does both by itself once the
details below are saved as GitHub secrets.

## What you need

- **Apple Developer Program membership**, about **US$99 / AU$149 per year**:
  <https://developer.apple.com/programs/enroll/>
  - *As an individual:* uses your own Apple ID (with two-factor authentication). Macs show your name
    as the developer.
  - *As an organisation (e.g. the school):* shows the school's name, but needs the organisation's
    D-U-N-S number and someone authorised to sign agreements. Enrolment can take a few days.
- **A Mac, once**, to create the certificate (any Mac you can sign in to).

## Steps

1. **Create a certificate request** (on the Mac): open **Keychain Access** → menu **Keychain Access →
   Certificate Assistant → Request a Certificate From a Certificate Authority**. Enter your email,
   choose **Saved to disk**, and save the file.
2. **Create the certificate:** go to <https://developer.apple.com/account/resources/certificates>, click
   **+**, choose **Developer ID Application**, upload the request file, then download the certificate
   and double-click it so it is added to Keychain Access.
3. **Export it:** in Keychain Access → **My Certificates**, right-click **Developer ID Application: …** →
   **Export**, save as a `.p12` file and choose a password.
4. **Turn the file into text** (Terminal on the Mac): `base64 -i Certificates.p12 | pbcopy`
   (this copies it).
5. **Find the exact certificate name** (Terminal): `security find-identity -v -p codesigning`. It looks
   like `Developer ID Application: Jane Smith (AB12CD34EF)`. The part in brackets is your **Team ID**.
6. **Create an app-specific password** for notarisation: <https://account.apple.com> → **Sign-In and
   Security → App-Specific Passwords** → **+**, name it "SchoolScribe notarisation".
7. **Save six secrets on GitHub:** repository **Settings → Secrets and variables → Actions → New
   repository secret**:

   | Secret name | Value |
   |---|---|
   | `APPLE_CERTIFICATE` | the text copied in step 4 |
   | `APPLE_CERTIFICATE_PASSWORD` | the `.p12` password from step 3 |
   | `APPLE_SIGNING_IDENTITY` | the full name from step 5 |
   | `APPLE_ID` | the Apple ID email of the developer account |
   | `APPLE_PASSWORD` | the app-specific password from step 6 |
   | `APPLE_TEAM_ID` | the Team ID from step 5 |

8. **Build** (the build adds Apple's public *Developer ID G2* intermediate certificate itself): GitHub → **Actions → Mac build (Apple Silicon) → Run workflow**. The log says
   "Signing with a Developer ID certificate and notarising with Apple". Notarisation adds a few minutes.
   Put the new `.dmg` on the release.

Secrets are encrypted by GitHub and never shown in logs. Check the certificate's expiry date on the
Certificates page and renew it before then; the membership must stay paid for notarisation to keep
working on new versions.

## Why each secret is needed

| Secret | Why |
|---|---|
| `APPLE_CERTIFICATE` | The Developer ID certificate *and its private key*: puts your name on the app. Whoever has it can sign apps as you, so it lives only in GitHub's encrypted secrets and your private folder. |
| `APPLE_CERTIFICATE_PASSWORD` | The lock on that certificate file. |
| `APPLE_SIGNING_IDENTITY`, `APPLE_TEAM_ID` | Which certificate and which developer team to use. Not secret (they are printed on the certificate). |
| `APPLE_ID`, `APPLE_PASSWORD` | Let GitHub's Mac sign in to Apple to send each new version for notarisation. `APPLE_PASSWORD` is an **app-specific password**, not your real Apple password: it can only do this job and can be deleted at any time. |

## When something needs renewing

- **Changing your Apple ID password deletes all app-specific passwords.** Notarisation then fails
  ("invalid credentials"). Make a new app-specific password and replace the `APPLE_PASSWORD` secret.
- **The certificate expires** (the current one on 31 December 2027). Before then, create a new
  certificate request (`openssl` on Windows or Keychain Access on a Mac), make a new Developer ID
  Application certificate, and replace `APPLE_CERTIFICATE` and `APPLE_CERTIFICATE_PASSWORD`. Apps
  signed before the expiry date keep opening.
- **The membership lapses** (renewal date on the Membership page). New versions can't be notarised
  until it's renewed.
- **Lost or leaked certificate:** revoke it on the Certificates page, then make a new one as above.

To replace a secret: repository **Settings → Secrets and variables → Actions → (secret) → Update**, or
`gh secret set NAME --repo Harish-Yalamanchi/schoolscribe` and paste when asked.

## Windows, for comparison

The "Windows protected your PC" message goes away in the same way: by signing the installer with a
code-signing certificate (for example Microsoft's *Trusted Signing* service, or a certificate from a
certificate authority). That is a separate purchase and isn't set up yet.
