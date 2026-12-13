"use strict";

const fs = require("node:fs");
const path = require("node:path");

const SUPPORTED = new Set([
  "darwin-arm64",
  "darwin-x64",
  "linux-x64",
  "linux-arm64",
  "win32-x64",
]);

function target() {
  return `${process.platform}-${process.arch}`;
}

function binaryName(key = target()) {
  const ext = key.startsWith("win32-") ? ".exe" : "";
  return `loilonote-${key}${ext}`;
}

function vendorDir() {
  return path.join(__dirname, "..", "vendor");
}

/** Absolute path to the binary, or throw with a helpful message. */
function binaryPath() {
  if (process.env.LOILONOTE_BINARY) {
    const p = path.resolve(process.env.LOILONOTE_BINARY);
    if (!fs.existsSync(p)) {
      throw new Error(`LOILONOTE_BINARY does not exist: ${p}`);
    }
    return p;
  }

  const key = target();
  const vendored = path.join(vendorDir(), binaryName(key));
  if (fs.existsSync(vendored)) {
    return vendored;
  }

  // Local development: `cargo build --release` in the repository.
  const local = path.join(
    __dirname,
    "..",
    "target",
    "release",
    process.platform === "win32" ? "loilonote.exe" : "loilonote",
  );
  if (fs.existsSync(local)) {
    return local;
  }

  throw new Error(`no loilonote binary for ${key}`);
}

function installHint() {
  return [
    "Reinstall the package to download the binary:",
    "  npm install -g loilonote-cli",
    "",
    "Or point at an existing binary:",
    "  LOILONOTE_BINARY=/path/to/loilonote loilonote help",
    "",
    `Supported: ${[...SUPPORTED].join(", ")}`,
  ].join("\n");
}

module.exports = { SUPPORTED, target, binaryName, binaryPath, installHint, vendorDir };
