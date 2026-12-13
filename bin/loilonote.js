#!/usr/bin/env node
"use strict";

const { spawn } = require("node:child_process");
const { binaryPath, installHint } = require("../lib/binary");

let bin;
try {
  bin = binaryPath();
} catch (err) {
  console.error(`loilonote: ${err.message}`);
  console.error(installHint());
  process.exit(1);
}

const child = spawn(bin, process.argv.slice(2), {
  stdio: "inherit",
  env: process.env,
});

child.on("error", (err) => {
  console.error(`loilonote: failed to start the binary: ${err.message}`);
  console.error(installHint());
  process.exit(1);
});

child.on("exit", (code, signal) => {
  if (signal) {
    process.kill(process.pid, signal);
    return;
  }
  process.exit(code === null ? 1 : code);
});
