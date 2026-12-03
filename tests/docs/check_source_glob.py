# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

"""Run outside Bazel's sandbox: ensure generated outputs never become inputs."""

import os
import subprocess
from contextlib import ExitStack
from pathlib import Path
from tempfile import TemporaryDirectory


def main():
    root = Path(__file__).resolve().parents[2]
    env = dict(os.environ, USE_BAZEL_VERSION=(root / ".bazelversion").read_text().strip())
    with ExitStack() as stack:
        temp_root = "/tmp/opencode" if Path("/tmp/opencode").is_dir() else None
        external = Path(stack.enter_context(TemporaryDirectory(dir=temp_root)))
        for suffix in (".md", ".json", ".html"):
            (external / ("generated" + suffix)).write_text("{}")
        link = root / ("bazel-docs-glob-probe-" + external.name)
        link.symlink_to(external, target_is_directory=True)
        stack.callback(link.unlink)
        probe_paths = [link]
        for name in ("_build", ".cache", "target", "env", "venv"):
            parent = root / name
            if not parent.exists():
                parent.mkdir()
                stack.callback(parent.rmdir)
            probe = Path(stack.enter_context(TemporaryDirectory(prefix="glob-probe-", dir=parent)))
            (probe / "generated.json").write_text("{}")
            probe_paths.append(probe)
        venv = Path(stack.enter_context(TemporaryDirectory(prefix=".venv-glob-probe-", dir=root)))
        (venv / "generated.md").write_text("# Generated")
        probe_paths.append(venv)
        authored = root / ("authored-glob-probe-" + external.name + ".json")
        with authored.open("x") as stream:
            stream.write("{}")
        stack.callback(authored.unlink)
        result = subprocess.run(
            ["bazel", "query", "labels(srcs, //:_needs_json/_sources)", "--output=label"],
            cwd=root,
            env=env,
            text=True,
            capture_output=True,
            check=True,
        )
        labels = set(result.stdout.splitlines())
        bad = [
            label
            for label in sorted(labels)
            if any(label.startswith("//:" + str(p.relative_to(root)) + "/") for p in probe_paths)
        ]
        assert not bad, "Generated/local inputs collected:\n" + "\n".join(bad)
        assert "//:docs/design/design.md" in labels, "Authored Markdown was lost"
        assert "//:" + authored.name in labels, "Authored JSON was lost"
        assert not any(label.startswith("//:bazel-") for label in labels), "Build output collected"


if __name__ == "__main__":
    main()
