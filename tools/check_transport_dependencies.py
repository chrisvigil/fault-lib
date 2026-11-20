# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)
"""Prove the standalone core consumer resolves no native transport packages."""

import pathlib
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[1]
result = subprocess.run(
    [
        "cargo",
        "tree",
        "--locked",
        "--manifest-path",
        str(ROOT / "tests/fixtures/custom_transport/Cargo.toml"),
        "-e",
        "normal,build",
        "--prefix",
        "none",
        "--format",
        "{p}",
    ],
    check=True,
    text=True,
    capture_output=True,
)
packages = {line.split()[0] for line in result.stdout.splitlines() if line.strip()}
assert {"common", "fault_lib", "dfm_lib"} <= packages, result.stdout
native = sorted(
    name
    for name in packages
    if name.startswith("iceoryx2") or name == "fault_transport_iceoryx2"
)
assert not native, f"Core consumer pulled native packages: {native}"
print(f"Core consumer: {len(packages)} packages; no native transport dependencies")
