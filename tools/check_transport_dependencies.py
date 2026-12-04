# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

"""Check portable and native dependency graphs for the standalone consumer."""

import argparse
import os
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
FIXTURE = "tests/fixtures/custom_sink"


def command(*args, env=None):
    return subprocess.check_output(args, cwd=ROOT, env=env, text=True)


def cargo_graph(native):
    result = command(
        "cargo", "tree", "--locked", "--manifest-path", f"{FIXTURE}/Cargo.toml",
        "-e", "normal,build", "--prefix", "none", "--format", "{p}",
        *(("--features", "native") if native else ()),
    )
    packages = {line.split()[0] for line in result.splitlines() if line.strip()}
    if not {"common", "fault_lib", "dfm_lib"} <= packages:
        raise SystemExit(f"Consumer libraries missing from Cargo graph:\n{result}")
    return {package for package in packages if package.startswith("iceoryx2")}


def bazel_graph(native):
    result = command(
        "bazel", "cquery", f"deps(//{FIXTURE}:tests)", "--output=label",
        f"--//:iceoryx2={'true' if native else 'false'}",
        env=dict(os.environ, USE_BAZEL_VERSION=(ROOT / ".bazelversion").read_text().strip()),
    )
    labels = {line.split()[0] for line in result.splitlines() if line.strip()}
    for package in ("common", "fault_lib", "dfm_lib"):
        if not any(f"//src/{package}:{package}" in label for label in labels):
            raise SystemExit(f"{package} missing from Bazel graph")
    return {
        label for label in labels
        if label.startswith("@") and re.search(r"[:@/+_]iceoryx2(?:$|[-_/:])", label)
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bazel", action="store_true", help="check Bazel instead of Cargo")
    args = parser.parse_args()
    graph = bazel_graph if args.bazel else cargo_graph
    portable = graph(native=False)
    if portable:
        raise SystemExit(f"Portable consumer pulled native packages: {sorted(portable)}")
    if not graph(native=True):
        raise SystemExit("Native positive-control graph is missing iceoryx2")
    print("Portable consumer has no iceoryx2 dependencies; native control contains iceoryx2")


if __name__ == "__main__":
    main()
