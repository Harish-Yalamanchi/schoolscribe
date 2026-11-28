Pass 2 (code re-attached, updated). Fixed from your list: #1 missing folder keeps entries queued
(test renames the folder away and back); #2 the everyday-word exemption list is cut to words common
in lower case in school email, and names seen only at a sentence start become known names when the
word never appears in lower case; #3 changing the audience clears the draft; #4 checkpoint after
delete_audio; #5 deleting a meeting whose row is still "recording" is refused (retention already
skips such rows: `is_due` returns false for status "recording"); #6 speaker_clip applies the same
path-shape check as deletion; #7 privacy test now scans Cargo.lock for any package depending on an
HTTP client (it found tauri → reqwest, only under cfg(android/iOS), and sherpa-onnx-sys → ureq, a
build-dependency; both documented exceptions), scans for raw sockets, and the CSP now has
form-action/base-uri/object-src/frame-src 'none'.
Deferred #8 (non-Windows race): there is no macOS build yet; noted for the port.
Now: (1) verify the fixes, especially #1/#2/#3; (2) anything still able to leak another pupil's name
into a copied parent email, keep pupil data past 21 days, or bypass the notice. Same format, max 700 words.
