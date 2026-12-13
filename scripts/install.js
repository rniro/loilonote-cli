#!/usr/bin/env node
"use strict";

// Downloads the platform binary from GitHub Releases and verifies its SHA-256.
// Escape hatches:
//   LOILONOTE_SKIP_DOWNLOAD=1  skip (useful in CI / offline installs)
//   LOILONOTE_BINARY=...       use an existing binary
//   LOILONOTE_RELEASE_BASE=... override the release URL (testing)

const crypto = require("node:crypto");
const fs = require("node:fs");
const http = require("node:http");
const https = require("node:https");
const path = require("node:path");

const pkg = require("../package.json");
const { SUPPORTED, target, binaryName, vendorDir } = require("../lib/binary");

const MAX_REDIRECTS = 5;

function log(msg) {
  console.log(`loilonote: ${msg}`);
}

function warn(msg) {
  console.warn(`loilonote: ${msg}`);
}

function releaseBase() {
  if (process.env.LOILONOTE_RELEASE_BASE) {
    return process.env.LOILONOTE_RELEASE_BASE.replace(/\/+$/, "");
  }
  return `https://github.com/rniro/loilonote-cli/releases/download/v${pkg.version}`;
}

function download(url, redirects = 0) {
  return new Promise((resolve, reject) => {
    if (redirects > MAX_REDIRECTS) {
      reject(new Error(`too many redirects: ${url}`));
      return;
    }
    const mod = url.startsWith("http:") ? http : https;
    const req = mod.get(
      url,
      {
        headers: {
          "user-agent": `loilonote-npm/${pkg.version}`,
          accept: "application/octet-stream",
        },
      },
      (res) => {
        const status = res.statusCode || 0;
        if ([301, 302, 303, 307, 308].includes(status)) {
          const next = res.headers.location;
          res.resume();
          if (!next) {
            reject(new Error(`redirect without Location: ${url}`));
            return;
          }
          resolve(download(new URL(next, url).toString(), redirects + 1));
          return;
        }
        if (status !== 200) {
          let body = "";
          res.setEncoding("utf8");
          res.on("data", (c) => {
            if (body.length < 300) body += c;
          });
          res.on("end", () =>
            reject(new Error(`HTTP ${status} for ${url}${body ? `: ${body.trim()}` : ""}`)),
          );
          return;
        }
        const chunks = [];
        res.on("data", (c) => chunks.push(c));
        res.on("end", () => resolve(Buffer.concat(chunks)));
        res.on("error", reject);
      },
    );
    req.on("error", reject);
    req.setTimeout(60000, () => req.destroy(new Error(`timeout: ${url}`)));
  });
}

async function main() {
  if (process.env.LOILONOTE_SKIP_DOWNLOAD === "1") {
    log("skipping binary download (LOILONOTE_SKIP_DOWNLOAD=1)");
    return;
  }
  if (process.env.LOILONOTE_BINARY) {
    log("using LOILONOTE_BINARY, skipping download");
    return;
  }

  const key = target();
  if (!SUPPORTED.has(key)) {
    warn(`no prebuilt binary for ${key}; install Rust and build from source`);
    warn("see https://github.com/rniro/loilonote-cli#build-and-install");
    return;
  }

  const dir = vendorDir();
  const dest = path.join(dir, binaryName(key));
  if (fs.existsSync(dest)) {
    log(`binary already present (${key})`);
    return;
  }

  const base = releaseBase();
  const asset = binaryName(key);
  const sumsUrl = `${base}/SHA256SUMS`;
  const binUrl = `${base}/${asset}`;

  log(`downloading ${asset} (v${pkg.version})`);
  const sums = (await download(sumsUrl)).toString("utf8");
  const line = sums
    .split(/\r?\n/)
    .map((l) => l.trim())
    .find((l) => l.endsWith(asset) || l.endsWith(`*${asset}`));
  if (!line) {
    throw new Error(`${asset} is not listed in SHA256SUMS`);
  }
  const expected = line.split(/\s+/)[0].toLowerCase();
  if (!/^[0-9a-f]{64}$/.test(expected)) {
    throw new Error(`invalid checksum for ${asset}`);
  }

  const bytes = await download(binUrl);
  const actual = crypto.createHash("sha256").update(bytes).digest("hex");
  if (actual !== expected) {
    throw new Error(`checksum mismatch for ${asset}: expected ${expected}, got ${actual}`);
  }

  fs.mkdirSync(dir, { recursive: true });
  const tmp = `${dest}.tmp`;
  fs.writeFileSync(tmp, bytes, { mode: 0o755 });
  fs.renameSync(tmp, dest);
  if (process.platform !== "win32") {
    fs.chmodSync(dest, 0o755);
  }
  log(`installed ${key} binary (${bytes.length} bytes)`);
}

main().catch((err) => {
  console.error(`loilonote: failed to install the binary: ${err.message}`);
  console.error("");
  console.error("You can retry with: npm rebuild loilonote-cli");
  console.error("Or skip the download: LOILONOTE_SKIP_DOWNLOAD=1 npm install -g loilonote-cli");
  process.exit(1);
});
