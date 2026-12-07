#!/usr/bin/env node
// Writes latest.json, the static manifest SchoolScribe's updater reads (Tauri v2 format).
// Plain Node, no dependencies. See docs/RELEASING.md.
//
//   node scripts/make-latest-json.mjs --version 0.7.0 --notes "What changed" \
//     --win-sig SchoolScribe-Windows-setup.exe.sig --mac-sig SchoolScribe-Mac.app.tar.gz.sig \
//     [--pub-date 2026-12-04T12:00:00Z] [--out latest.json]
//
// The .sig files are the ones `tauri build` writes next to the installers when
// TAURI_SIGNING_PRIVATE_KEY is set. The app checks every download against its built-in public key
// and against the version named inside the signature, so this file only points at signed assets.

import { existsSync, readFileSync, statSync, writeFileSync } from "node:fs";

const REPO = "https://github.com/Harish-Yalamanchi/schoolscribe/releases/download";
const ASSETS = {
  "windows-x86_64": { file: "SchoolScribe-Windows-setup.exe", sigArg: "win-sig" },
  "darwin-aarch64": { file: "SchoolScribe-Mac.app.tar.gz", sigArg: "mac-sig" },
};
const SEMVER = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?$/;

function fail(msg) {
  console.error(`make-latest-json: ${msg}`);
  process.exit(1);
}

function parseArgs(argv) {
  const known = new Set(["version", "notes", "win-sig", "mac-sig", "pub-date", "out"]);
  const out = {};
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (!a.startsWith("--")) fail(`unexpected argument "${a}"`);
    const key = a.slice(2);
    if (!known.has(key)) fail(`unknown option --${key}`);
    const value = argv[i + 1];
    if (value === undefined || value.startsWith("--")) fail(`--${key} needs a value`);
    out[key] = value;
    i++;
  }
  return out;
}

function readSignature(path, label) {
  if (!path) fail(`--${label} is required`);
  if (!existsSync(path) || !statSync(path).isFile()) fail(`--${label}: no such file ${path}`);
  const sig = readFileSync(path, "utf8").trim();
  if (!sig) fail(`--${label}: ${path} is empty`);
  // A Tauri .sig file is one line of base64 (a minisign signature with its trusted comment).
  if (!/^[A-Za-z0-9+/]+={0,2}$/.test(sig)) fail(`--${label}: ${path} does not look like a Tauri signature`);
  const decoded = Buffer.from(sig, "base64").toString("utf8");
  if (!decoded.startsWith("untrusted comment:") || !decoded.includes("trusted comment:")) {
    fail(`--${label}: ${path} is not a minisign signature`);
  }
  // The app requires the version inside the signature to match (requireSignedVersion).
  const trusted = decoded.split("\n").find((l) => l.startsWith("trusted comment:")) ?? "";
  const signed = trusted.split("\t").find((f) => f.startsWith("version:"))?.slice("version:".length).trim();
  if (signed !== version) {
    fail(`--${label}: ${path} was signed for version "${signed ?? "none"}", not ${version}; rebuild with the right version`);
  }
  return sig;
}

const args = parseArgs(process.argv.slice(2));
const version = (args.version ?? "").replace(/^v/, "");
if (!SEMVER.test(version)) fail(`--version must be semver like 0.7.0 (got "${args.version ?? ""}")`);
const notes = (args.notes ?? "").trim();
if (!notes) fail("--notes is required (a short line shown to staff)");

let pubDate = new Date();
if (args["pub-date"]) {
  pubDate = new Date(args["pub-date"]);
  if (Number.isNaN(pubDate.getTime())) fail(`--pub-date is not a valid date: ${args["pub-date"]}`);
}

const platforms = {};
for (const [platform, { file, sigArg }] of Object.entries(ASSETS)) {
  // Without the Mac update files (see docs/RELEASING.md) only Windows copies are offered the update.
  if (sigArg === "mac-sig" && args[sigArg] === undefined) {
    console.warn("no --mac-sig: Mac copies won't be offered this update");
    continue;
  }
  platforms[platform] = {
    signature: readSignature(args[sigArg], sigArg),
    url: `${REPO}/v${version}/${file}`,
  };
}

const manifest = { version, notes, pub_date: pubDate.toISOString().replace(/\.\d{3}Z$/, "Z"), platforms };
const outPath = args.out ?? "latest.json";
writeFileSync(outPath, JSON.stringify(manifest, null, 2) + "\n");
console.log(`wrote ${outPath} for SchoolScribe ${version}`);
