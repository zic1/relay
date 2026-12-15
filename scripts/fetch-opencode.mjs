#!/usr/bin/env node
// Downloads the pinned OpenCode release that Relay runs as its agent engine (ADR-0008),
// checks it against the SHA-256 recorded below, and places the executable where Tauri's
// `externalBin` expects it: src-tauri/binaries/opencode-<target triple>[.exe].
//
// The hash is pinned here, not read from the release's own checksum file, so a replaced
// release asset is refused rather than trusted. Bumping the version means updating both.
//
// Usage: npm run fetch:opencode            (host target)
//        npm run fetch:opencode -- --force (download again even if present)

import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const VERSION = "2.5.1";
const RELEASES = `https://github.com/anomalyco/opencode/releases/download/v${VERSION}`;

/** Target triple → release asset, its SHA-256, and the executable inside the zip. */
const ASSETS = {
  "x86_64-pc-windows-msvc": {
    file: "opencode-windows-x64.zip",
    sha256: "0072544b2a8bc9c8abbd866c7989bf41e70e8ff003b077acec8edbe63e7fe430",
    inner: "opencode.exe",
  },
};

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const binaries = join(root, "src-tauri", "binaries");

function hostTriple() {
  const out = execFileSync("rustc", ["-vV"], { encoding: "utf8" });
  const line = out.split(/\r?\n/).find((l) => l.startsWith("host:"));
  if (!line) throw new Error("Couldn't read the host target from `rustc -vV`.");
  return line.slice("host:".length).trim();
}

function sha256(bytes) {
  return createHash("sha256").update(bytes).digest("hex");
}

async function main() {
  const force = process.argv.includes("--force");
  const triple = hostTriple();
  const asset = ASSETS[triple];
  if (!asset) {
    console.error(
      `No pinned OpenCode build for ${triple} yet (Relay is Windows-first). ` +
        `Supported: ${Object.keys(ASSETS).join(", ")}.`,
    );
    process.exit(1);
  }
  const ext = triple.includes("windows") ? ".exe" : "";
  const dest = join(binaries, `opencode-${triple}${ext}`);
  const stamp = `${dest}.sha256`;
  if (!force && existsSync(dest) && existsSync(stamp) && readFileSync(stamp, "utf8").trim() === asset.sha256) {
    console.log(`OpenCode ${VERSION} is already in place: ${dest}`);
    return;
  }

  const url = `${RELEASES}/${asset.file}`;
  console.log(`Downloading ${url}`);
  const res = await fetch(url, { redirect: "follow" });
  if (!res.ok) throw new Error(`Download failed: HTTP ${res.status}`);
  const zip = Buffer.from(await res.arrayBuffer());
  const got = sha256(zip);
  if (got !== asset.sha256) {
    throw new Error(`Checksum mismatch for ${asset.file}: expected ${asset.sha256}, got ${got}. Nothing was installed.`);
  }
  console.log(`Verified SHA-256 ${got}`);

  // Extract into an empty temporary directory, then move only the executable into place.
  const work = mkdtempSync(join(tmpdir(), "relay-opencode-"));
  try {
    const zipPath = join(work, asset.file);
    const out = join(work, "x");
    mkdirSync(out);
    writeFileSync(zipPath, zip);
    // bsdtar reads zip files. On Windows name the system copy: a GNU tar earlier on PATH
    // (Git Bash, MSYS) can't.
    const tar = process.platform === "win32" ? join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe") : "tar";
    execFileSync(tar, ["-xf", zipPath, "-C", out], { stdio: "inherit" });
    const exe = join(out, asset.inner);
    if (!existsSync(exe)) throw new Error(`${asset.inner} wasn't found in ${asset.file}.`);
    mkdirSync(binaries, { recursive: true });
    copyFileSync(exe, dest);
    writeFileSync(stamp, `${asset.sha256}\n`);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
  console.log(`Installed OpenCode ${VERSION} → ${dest}`);
}

main().catch((e) => {
  console.error(e instanceof Error ? e.message : e);
  process.exit(1);
});
