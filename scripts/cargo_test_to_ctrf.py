#!/usr/bin/env python3
"""Convert `cargo test` standard output into a minimal CTRF JSON report."""

import json
import re
import sys
from pathlib import Path

TEST_LINE_RE = re.compile(r"^test\s+(\S+)\s+\.\.\.\s+(ok|FAILED|ignored)\b")
STATUS_MAP = {
    "ok": "passed",
    "FAILED": "failed",
    "ignored": "skipped",
}


# @spec-def DIST-CTRF-01: Convert cargo test output into CTRF JSON test reports
# KIND: functional
# WHEN `parse_cargo_test_output` processes `cargo test` lines (`ok`, `FAILED`, `ignored`)
# THEN Emits normalized CTRF test entries with `passed`, `failed`, and `skipped` statuses
def parse_cargo_test_output(text: str) -> list[dict[str, str]]:
    tests: list[dict[str, str]] = []
    for line in text.splitlines():
        match = TEST_LINE_RE.match(line.strip())
        if not match:
            continue
        name, raw_status = match.groups()
        tests.append(
            {
                "name": name,
                "status": STATUS_MAP[raw_status],
            }
        )
    return tests


def main() -> int:
    if len(sys.argv) > 1 and sys.argv[1] != "-":
        raw = Path(sys.argv[1]).read_text(encoding="utf-8")
    else:
        raw = sys.stdin.read()

    payload = {"results": {"tests": parse_cargo_test_output(raw)}}
    json.dump(payload, sys.stdout, indent=2)
    sys.stdout.write("\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
