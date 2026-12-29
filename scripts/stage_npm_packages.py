#!/usr/bin/env python3
"""Stage the `see4spec` npm package and its platform-specific binary packages."""

import argparse
import json
import os
import re
import shutil
import sys
from pathlib import Path

SEMVER_RE = re.compile(r"^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$")

PLATFORMS = {
    "linux-x64": {
        "pkg": "see4spec-linux-x64",
        "os": ["linux"],
        "cpu": ["x64"],
        "bin": "see4spec",
        "label": "Linux x64 (static musl)",
    },
    "linux-arm64": {
        "pkg": "see4spec-linux-arm64",
        "os": ["linux"],
        "cpu": ["arm64"],
        "bin": "see4spec",
        "label": "Linux ARM64 (static musl)",
    },
    "darwin-arm64": {
        "pkg": "see4spec-darwin-arm64",
        "os": ["darwin"],
        "cpu": ["arm64"],
        "bin": "see4spec",
        "label": "macOS Apple Silicon",
    },
    "darwin-x64": {
        "pkg": "see4spec-darwin-x64",
        "os": ["darwin"],
        "cpu": ["x64"],
        "bin": "see4spec",
        "label": "macOS Intel x64",
    },
    "win32-x64": {
        "pkg": "see4spec-win32-x64",
        "os": ["win32"],
        "cpu": ["x64"],
        "bin": "see4spec.exe",
        "label": "Windows x64",
    },
}

REPO_URL = "git+https://github.com/dselck/See4Spec.git"
HOMEPAGE_URL = "https://dselck.github.io/See4Spec/"
BUGS_URL = "https://github.com/dselck/See4Spec/issues"


def normalize_version(raw: str) -> str:
    version = raw.strip()
    if version.startswith("v"):
        version = version[1:]
    if not SEMVER_RE.match(version):
        raise ValueError(
            f"Invalid semver `{raw}` (expected X.Y.Z or X.Y.Z-prerelease, optional leading v)"
        )
    return version


def parse_platforms(raw: str) -> list[str]:
    selected = [item.strip() for item in raw.split(",") if item.strip()]
    if not selected:
        raise ValueError("--platforms must specify at least one platform")
    unknown = [p for p in selected if p not in PLATFORMS]
    if unknown:
        raise ValueError(
            f"Unknown platform(s): {', '.join(unknown)}. Valid: {', '.join(PLATFORMS)}"
        )
    return selected


# @spec-def DIST-NPM-01: Stage version-pinned multi-platform npm packages with executable binaries
# KIND: functional
# GIVEN Compiled release binaries for target platforms and a release semver tag (optional leading `v`)
# WHEN `stage_platform_package` and `stage_main_package` write npm manifests and binaries
# THEN Rejects invalid semver, unknown platforms, empty binaries (`ValueError`), and missing binaries (`FileNotFoundError`); stages platform packages with `+x` mode and `os`/`cpu` metadata; copies `README.md` and pins `optionalDependencies` in `see4spec`
def stage_platform_package(
    platform_key: str,
    version: str,
    binaries_dir: Path,
    out_dir: Path,
) -> tuple[str, int]:
    spec = PLATFORMS[platform_key]
    bin_name = spec["bin"]
    src_bin = binaries_dir / platform_key / bin_name
    if not src_bin.is_file():
        raise FileNotFoundError(f"Missing binary for {platform_key}: {src_bin}")

    size_bytes = src_bin.stat().st_size
    if size_bytes == 0:
        raise ValueError(f"Binary for {platform_key} is empty: {src_bin}")

    pkg_name = spec["pkg"]
    pkg_dir = out_dir / pkg_name
    bin_dir = pkg_dir / "bin"
    bin_dir.mkdir(parents=True, exist_ok=True)

    dst_bin = bin_dir / bin_name
    shutil.copy2(src_bin, dst_bin)
    if not bin_name.endswith(".exe"):
        os.chmod(dst_bin, 0o755)

    manifest = {
        "name": pkg_name,
        "version": version,
        "description": f"Prebuilt {spec['label']} binary for see4spec",
        "license": "MIT",
        "os": spec["os"],
        "cpu": spec["cpu"],
        "files": [f"bin/{bin_name}"],
        "preferUnplugged": True,
        "homepage": HOMEPAGE_URL,
        "repository": {
            "type": "git",
            "url": REPO_URL,
        },
        "bugs": {
            "url": BUGS_URL,
        },
    }
    (pkg_dir / "package.json").write_text(
        json.dumps(manifest, indent=2) + "\n", encoding="utf-8"
    )
    return pkg_name, size_bytes


def stage_main_package(repo_root: Path, version: str, out_dir: Path) -> str:
    template_dir = repo_root / "npm" / "see4spec"
    template_pkg = template_dir / "package.json"
    template_bin = template_dir / "bin" / "see4spec.js"
    readme_src = repo_root / "README.md"

    if not template_pkg.is_file():
        raise FileNotFoundError(f"Missing template manifest: {template_pkg}")
    if not template_bin.is_file():
        raise FileNotFoundError(f"Missing template bin script: {template_bin}")
    if not readme_src.is_file():
        raise FileNotFoundError(f"Missing README.md: {readme_src}")

    manifest = json.loads(template_pkg.read_text(encoding="utf-8"))
    manifest["version"] = version
    opt_deps = manifest.get("optionalDependencies", {})
    for dep_name in list(opt_deps.keys()):
        opt_deps[dep_name] = version
    manifest["optionalDependencies"] = opt_deps

    pkg_dir = out_dir / "see4spec"
    bin_dir = pkg_dir / "bin"
    bin_dir.mkdir(parents=True, exist_ok=True)

    (pkg_dir / "package.json").write_text(
        json.dumps(manifest, indent=2) + "\n", encoding="utf-8"
    )
    dst_bin = bin_dir / "see4spec.js"
    shutil.copy2(template_bin, dst_bin)
    os.chmod(dst_bin, 0o755)
    shutil.copy2(readme_src, pkg_dir / "README.md")
    return manifest["name"]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--version",
        required=True,
        help="Release version or git tag (e.g. v0.1.0 or 0.1.0)",
    )
    parser.add_argument(
        "--binaries-dir",
        required=True,
        type=Path,
        help="Directory containing <platform>/see4spec[.exe] subdirectories",
    )
    parser.add_argument(
        "--out",
        required=True,
        type=Path,
        help="Output directory where staged npm package folders will be written",
    )
    parser.add_argument(
        "--platforms",
        default=",".join(PLATFORMS.keys()),
        help="Comma-separated list of platform keys to stage",
    )
    args = parser.parse_args()

    try:
        version = normalize_version(args.version)
        selected_platforms = parse_platforms(args.platforms)
    except ValueError as err:
        print(f"error: {err}", file=sys.stderr)
        return 1

    repo_root = Path(__file__).resolve().parent.parent
    out_dir = args.out
    if out_dir.exists():
        shutil.rmtree(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)

    staged: list[tuple[str, str]] = []
    try:
        for pkey in selected_platforms:
            pkg_name, size_bytes = stage_platform_package(
                pkey, version, args.binaries_dir, out_dir
            )
            staged.append((pkg_name, f"{size_bytes / (1024 * 1024):.2f} MB"))
        main_name = stage_main_package(repo_root, version, out_dir)
        staged.append((main_name, "wrapper + README"))
    except (FileNotFoundError, ValueError, json.JSONDecodeError) as err:
        print(f"error: {err}", file=sys.stderr)
        return 1

    print(f"Staged {len(staged)} npm packages at v{version} in `{out_dir}`:")
    for name, detail in staged:
        print(f"  - {name}@{version} ({detail})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
