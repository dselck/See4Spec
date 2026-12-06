#!/usr/bin/env python3
"""Run Python unittest suite under scripts/ and emit a CTRF JSON report."""

import argparse
import json
import sys
import time
import unittest
from pathlib import Path


class CtrfTestResult(unittest.TestResult):
    def __init__(self, scripts_dir: Path) -> None:
        super().__init__()
        self.scripts_dir = scripts_dir
        self.records: list[dict[str, object]] = []
        self._started_at: float = 0.0

    def startTest(self, test: unittest.TestCase) -> None:
        super().startTest(test)
        self._started_at = time.monotonic()

    def _record(self, test: unittest.TestCase, status: str, message: str | None = None) -> None:
        elapsed_ms = round((time.monotonic() - self._started_at) * 1000.0, 2)
        entry: dict[str, object] = {
            "name": getattr(test, "_testMethodName", str(test)),
            "status": status,
            "duration": elapsed_ms,
        }
        mod = sys.modules.get(test.__class__.__module__)
        mod_file = getattr(mod, "__file__", None)
        if mod_file:
            try:
                rel = Path(mod_file).resolve().relative_to(self.scripts_dir.parent.resolve())
                entry["filePath"] = str(rel).replace("\\", "/")
            except ValueError:
                entry["filePath"] = mod_file
        if message:
            entry["message"] = message
        self.records.append(entry)

    def addSuccess(self, test: unittest.TestCase) -> None:
        super().addSuccess(test)
        self._record(test, "passed")

    def addFailure(self, test: unittest.TestCase, err: object) -> None:
        super().addFailure(test, err)  # type: ignore[arg-type]
        self._record(test, "failed", self.failures[-1][1])

    def addError(self, test: unittest.TestCase, err: object) -> None:
        super().addError(test, err)  # type: ignore[arg-type]
        self._record(test, "failed", self.errors[-1][1])

    def addSkip(self, test: unittest.TestCase, reason: str) -> None:
        super().addSkip(test, reason)
        self._record(test, "skipped", reason)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, help="Optional file path to write CTRF JSON")
    args = parser.parse_args()

    scripts_dir = Path(__file__).resolve().parent
    loader = unittest.TestLoader()
    suite = loader.discover(str(scripts_dir), pattern="test_*.py")
    result = CtrfTestResult(scripts_dir)
    suite.run(result)

    payload = {"results": {"tests": result.records}}
    rendered = json.dumps(payload, indent=2) + "\n"
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(rendered, encoding="utf-8")
    else:
        sys.stdout.write(rendered)

    passed = sum(1 for r in result.records if r["status"] == "passed")
    failed = sum(1 for r in result.records if r["status"] == "failed")
    skipped = sum(1 for r in result.records if r["status"] == "skipped")
    print(
        f"Python tests: {len(result.records)} total ({passed} passed, {failed} failed, {skipped} skipped)",
        file=sys.stderr,
    )
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    raise SystemExit(main())
