#!/usr/bin/env python3
"""Fails when a crate depends across the layers or a workspace .rs file lacks an SPDX LicenseRef-MITNC-1.0 header."""
import json
import pathlib
import subprocess
import sys

APPS = {"bof3", "bof3-studio"}
UI = {"gpui", "ratatui", "cpal"}
SPDX = "SPDX-License-Identifier: LicenseRef-MITNC-1.0"

metadata = json.loads(subprocess.check_output(["cargo", "metadata", "--no-deps", "--format-version", "1", "--locked"]))
members = {package["name"] for package in metadata["packages"]}
failures = []
for package in metadata["packages"]:
    name = package["name"]
    needs = {dep["name"] for dep in package["dependencies"] if dep["kind"] != "dev"}
    for dep in sorted(needs & APPS):
        failures.append(f"{name} depends on the app {dep}")
    for dep in sorted(needs & UI):
        failures.append(f"{name} depends on the UI crate {dep}")
    if name.startswith("psx-"):
        for dep in sorted(needs & members):
            if not dep.startswith("psx-"):
                failures.append(f"{name} depends on {dep}, which is above the psx layer")
    crate_dir = pathlib.Path(package["manifest_path"]).parent
    for rs in sorted(crate_dir.rglob("*.rs")):
        if "target" in rs.parts:
            continue
        head = rs.read_text(encoding="utf-8", errors="replace").splitlines()[:5]
        if not any(SPDX in line for line in head):
            failures.append(f"{rs} is missing {SPDX}")
print("\n".join(failures) or "layers and spdx ok")
sys.exit(1 if failures else 0)
