#!/usr/bin/env node
"use strict";

const { spawnSync } = require("node:child_process");

const PLATFORMS = {
  "linux:x64": { pkg: "see4spec-linux-x64", bin: "bin/see4spec" },
  "linux:arm64": { pkg: "see4spec-linux-arm64", bin: "bin/see4spec" },
  "darwin:arm64": { pkg: "see4spec-darwin-arm64", bin: "bin/see4spec" },
  "darwin:x64": { pkg: "see4spec-darwin-x64", bin: "bin/see4spec" },
  "win32:x64": { pkg: "see4spec-win32-x64", bin: "bin/see4spec.exe" },
  // Windows ARM64 runs x64 binaries under Prism emulation
  "win32:arm64": { pkg: "see4spec-win32-x64", bin: "bin/see4spec.exe" },
};

function resolveBinary() {
  const override = process.env.SEE4SPEC_BINARY_PATH;
  if (override && override.trim()) {
    return override.trim();
  }

  const key = `${process.platform}:${process.arch}`;
  const entry = PLATFORMS[key];
  if (!entry) {
    process.stderr.write(
      `see4spec: unsupported platform "${process.platform}" (${process.arch}).\n` +
        "Install from source with Cargo or use the Docker image: https://github.com/dselck/See4Spec\n",
    );
    process.exit(1);
  }

  try {
    return require.resolve(`${entry.pkg}/${entry.bin}`);
  } catch {
    process.stderr.write(
      `see4spec: native binary package "${entry.pkg}" is not installed.\n` +
        "Ensure optional dependencies are enabled (do not pass --no-optional / --omit=optional) " +
        `or install "${entry.pkg}" directly.\n`,
    );
    process.exit(1);
  }
}

const binaryPath = resolveBinary();
const res = spawnSync(binaryPath, process.argv.slice(2), { stdio: "inherit" });

if (res.error) {
  process.stderr.write(`see4spec: failed to execute ${binaryPath}: ${res.error.message}\n`);
  process.exit(1);
}

if (res.signal) {
  try {
    process.kill(process.pid, res.signal);
  } catch {
    process.exit(128);
  }
}

process.exit(res.status ?? 0);
