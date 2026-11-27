#!/usr/bin/env python3
"""Build coach-<version>.zip from this repository.

Steps: UI build -> release sidecar (static CRT) -> staging -> zip.
Version comes from plugin.json; the sidecar version must match its Cargo.toml.
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent
DIST = ROOT / "dist"
TARGET_EXE = ROOT / "target" / "release" / "coach-sidecar.exe"


def run(command, cwd=ROOT, env=None):
    print("+", " ".join(str(part) for part in command))
    subprocess.run(command, cwd=cwd, check=True, env=env)


def read_versions():
    manifest = json.loads((ROOT / "plugin.json").read_text(encoding="utf-8"))
    cargo = (ROOT / "crates" / "coach-sidecar" / "Cargo.toml").read_text(encoding="utf-8")
    cargo_version = None
    for line in cargo.splitlines():
        if line.startswith("version = "):
            cargo_version = line.split("\"")[1]
            break
    return manifest["version"], cargo_version


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--skip-ui", action="store_true", help="reuse the existing ui/dist")
    parser.add_argument("--offline", action="store_true", help="build cargo without network")
    args = parser.parse_args()

    version, cargo_version = read_versions()
    if version != cargo_version:
        print(f"version mismatch: plugin.json {version} != Cargo.toml {cargo_version}")
        return 1

    if not args.skip_ui:
        npm = shutil.which("npm") or shutil.which("npm.cmd") or "npm"
        run([npm, "run", "build"], cwd=ROOT / "ui")

    env = dict(os.environ)
    env["RUSTFLAGS"] = "-C target-feature=+crt-static"
    if args.offline:
        env["CARGO_NET_OFFLINE"] = "true"
    run(["cmd", "/c", str(ROOT / "scripts" / "windows-cargo.cmd"), "build", "--release"], env=env)
    if not TARGET_EXE.is_file():
        print(f"missing sidecar binary: {TARGET_EXE}")
        return 1

    staging = DIST / "build"
    if staging.exists():
        shutil.rmtree(staging)
    shutil.copytree(ROOT / "ui" / "dist", staging / "ui")
    (staging / "bin").mkdir(parents=True)
    shutil.copy2(TARGET_EXE, staging / "bin" / "coach-sidecar.exe")
    shutil.copy2(ROOT / "plugin.json", staging / "plugin.json")
    if (ROOT / "NOTICE.md").is_file():
        shutil.copy2(ROOT / "NOTICE.md", staging / "NOTICE.md")

    target = DIST / f"coach-{version}.zip"
    with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED) as archive:
        for path in sorted(staging.rglob("*")):
            if path.is_file():
                archive.write(path, path.relative_to(staging).as_posix())
    size = target.stat().st_size
    print(f"{target} ({size} bytes)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
