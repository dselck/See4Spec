"use strict";

const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { describe, it } = require("node:test");

const WRAPPER = path.resolve(__dirname, "see4spec.js");

describe("npm see4spec wrapper", () => {
  // @spec DIST-WRAP-01
  it("resolves SEE4SPEC_BINARY_PATH, forwards args, propagates exit codes, and reports missing binaries", () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "see4spec-npm-test-"));
    try {
      const fakeBin = path.join(tmp, "fake-see4spec.sh");
      fs.writeFileSync(
        fakeBin,
        `#!/usr/bin/env sh
echo "args:$*"
if [ "$1" = "--fail" ]; then
  exit 42
fi
exit 0
`,
        { mode: 0o755 },
      );

      const okRes = spawnSync(process.execPath, [WRAPPER, "check", "--strict"], {
        env: { ...process.env, SEE4SPEC_BINARY_PATH: fakeBin },
        encoding: "utf8",
      });
      assert.equal(okRes.status, 0);
      assert.match(okRes.stdout, /args:check --strict/);

      const failRes = spawnSync(process.execPath, [WRAPPER, "--fail"], {
        env: { ...process.env, SEE4SPEC_BINARY_PATH: fakeBin },
        encoding: "utf8",
      });
      assert.equal(failRes.status, 42);

      const missingRes = spawnSync(process.execPath, [WRAPPER, "--version"], {
        env: {
          ...process.env,
          SEE4SPEC_BINARY_PATH: path.join(tmp, "does-not-exist"),
        },
        encoding: "utf8",
      });
      assert.equal(missingRes.status, 1);
      assert.match(missingRes.stderr, /failed to execute/);
    } finally {
      fs.rmSync(tmp, { recursive: true, force: true });
    }
  });
});
