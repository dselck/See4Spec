#!/usr/bin/env python3
"""Unit tests for Python release and CI helper scripts."""

import io
import json
import os
import re
import stat
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path

SCRIPTS_DIR = Path(__file__).resolve().parent
if str(SCRIPTS_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPTS_DIR))

import cargo_test_to_ctrf  # noqa: E402
import stage_npm_packages  # noqa: E402


class ScriptsTest(unittest.TestCase):
    def test_cargo_test_to_ctrf_converts_statuses(self) -> None:
        # @spec DIST-CTRF-01
        sample = """
running 4 tests
test tests::passes_cleanly ... ok
test tests::fails_loudly ... FAILED
test tests::skipped_case ... ignored
not a test summary line
"""
        parsed = cargo_test_to_ctrf.parse_cargo_test_output(sample)
        self.assertEqual(
            parsed,
            [
                {"name": "tests::passes_cleanly", "status": "passed"},
                {"name": "tests::fails_loudly", "status": "failed"},
                {"name": "tests::skipped_case", "status": "skipped"},
            ],
        )

        with tempfile.TemporaryDirectory() as tmp:
            log_path = Path(tmp) / "cargo.log"
            log_path.write_text(sample, encoding="utf-8")
            old_argv = sys.argv
            buf = io.StringIO()
            try:
                sys.argv = ["cargo_test_to_ctrf.py", str(log_path)]
                with redirect_stdout(buf):
                    rc = cargo_test_to_ctrf.main()
            finally:
                sys.argv = old_argv
            self.assertEqual(rc, 0)
            payload = json.loads(buf.getvalue())
            self.assertEqual(len(payload["results"]["tests"]), 3)

    # @spec DIST-NPM-01
    def test_stage_npm_packages_stages_binaries_and_pins_versions(self) -> None:
        self.assertEqual(stage_npm_packages.normalize_version("v0.2.0-rc.1"), "0.2.0-rc.1")
        with self.assertRaises(ValueError):
            stage_npm_packages.normalize_version("not-a-semver")
        with self.assertRaises(ValueError):
            stage_npm_packages.parse_platforms("linux-x64,plan9-mips")

        repo_root = SCRIPTS_DIR.parent
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            bins_dir = tmp_path / "bins"
            out_dir = tmp_path / "out"
            (bins_dir / "linux-x64").mkdir(parents=True)
            (bins_dir / "win32-x64").mkdir(parents=True)
            (bins_dir / "linux-x64" / "see4spec").write_bytes(b"ELF_MOCK")
            (bins_dir / "win32-x64" / "see4spec.exe").write_bytes(b"PE_MOCK")

            pkg_name, size_bytes = stage_npm_packages.stage_platform_package(
                "linux-x64", "1.2.3", bins_dir, out_dir
            )
            self.assertEqual(pkg_name, "see4spec-linux-x64")
            self.assertEqual(size_bytes, 8)
            bin_out = out_dir / "see4spec-linux-x64" / "bin" / "see4spec"
            self.assertTrue(bin_out.is_file())
            self.assertTrue(os.stat(bin_out).st_mode & stat.S_IXUSR)
            plat_manifest = json.loads(
                (out_dir / "see4spec-linux-x64" / "package.json").read_text(encoding="utf-8")
            )
            self.assertEqual(plat_manifest["os"], ["linux"])
            self.assertEqual(plat_manifest["cpu"], ["x64"])

            main_name = stage_npm_packages.stage_main_package(repo_root, "1.2.3", out_dir)
            self.assertEqual(main_name, "see4spec")
            main_manifest = json.loads(
                (out_dir / "see4spec" / "package.json").read_text(encoding="utf-8")
            )
            self.assertEqual(main_manifest["version"], "1.2.3")
            self.assertTrue(
                all(v == "1.2.3" for v in main_manifest["optionalDependencies"].values())
            )
            self.assertTrue((out_dir / "see4spec" / "README.md").is_file())

            # Empty and missing binary guards
            (bins_dir / "darwin-arm64").mkdir(parents=True)
            (bins_dir / "darwin-arm64" / "see4spec").write_bytes(b"")
            with self.assertRaises(ValueError):
                stage_npm_packages.stage_platform_package("darwin-arm64", "1.2.3", bins_dir, out_dir)
            with self.assertRaises(FileNotFoundError):
                stage_npm_packages.stage_platform_package("darwin-x64", "1.2.3", bins_dir, out_dir)

    def test_skills_sh_manifest_and_skill_frontmatters_are_valid(self) -> None:
        repo_root = SCRIPTS_DIR.parent
        manifest = json.loads((repo_root / "skills.sh.json").read_text(encoding="utf-8"))
        self.assertTrue(manifest.get("$schema", "").startswith("https://skills.sh/schemas/"))

        grouped: list[str] = []
        for group in manifest.get("groupings", []):
            self.assertTrue(group.get("title"))
            grouped.extend(group.get("skills", []))
        self.assertEqual(len(grouped), len(set(grouped)), "Duplicate skill in skills.sh.json")

        skill_dirs = sorted(p for p in (repo_root / "skills").iterdir() if p.is_dir())
        self.assertEqual(set(grouped), {p.name for p in skill_dirs})

        name_re = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")
        ref_link_re = re.compile(r"\]\((references/[^)#]+)\)")
        for skill_dir in skill_dirs:
            skill_md = skill_dir / "SKILL.md"
            self.assertTrue(skill_md.is_file(), f"Missing SKILL.md in {skill_dir}")
            text = skill_md.read_text(encoding="utf-8")
            m = re.match(r"^---\n(.*?)\n---\n(.*)$", text, re.S)
            self.assertIsNotNone(m, f"Missing YAML frontmatter in {skill_md}")
            fm_lines = m.group(1).splitlines()
            body = m.group(2)

            fm: dict[str, str] = {}
            for line in fm_lines:
                if line.startswith(" ") or line.startswith("\t") or ":" not in line:
                    continue
                k, v = line.split(":", 1)
                fm[k.strip()] = v.strip().strip('"')

            self.assertEqual(fm.get("name"), skill_dir.name)
            self.assertLessEqual(len(fm["name"]), 64)
            self.assertRegex(fm["name"], name_re)
            self.assertTrue(fm.get("description"))
            self.assertLessEqual(len(fm["description"]), 1024)
            self.assertEqual(fm.get("license"), "MIT")
            self.assertTrue(fm.get("compatibility"))
            self.assertLessEqual(len(fm["compatibility"]), 500)

            for rel_ref in ref_link_re.findall(body):
                self.assertTrue(
                    (skill_dir / rel_ref).is_file(),
                    f"Broken skill reference `{rel_ref}` in {skill_md}",
                )


if __name__ == "__main__":
    unittest.main()
