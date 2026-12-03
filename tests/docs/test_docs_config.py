# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

"""Check that the published guides build and appear in navigation."""

import ast
import fnmatch
import re
import unittest
from io import StringIO
from pathlib import Path
from tempfile import TemporaryDirectory

from python.runfiles import runfiles
from sphinx.application import Sphinx


class DocsConfigTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        resolver = runfiles.Create()
        cls.conf_path = Path(resolver.Rlocation("_main/docs/conf.py"))
        conf = cls.conf_path.read_text()
        cls.config = {
            node.targets[0].id: ast.literal_eval(node.value)
            for node in ast.parse(conf).body
            if isinstance(node, ast.Assign) and isinstance(node.targets[0], ast.Name)
        }
        cls.index = Path(resolver.Rlocation("_main/docs/index.rst")).read_text()

    def test_markdown_parser_enabled(self):
        assert "myst_parser" in self.config["extensions"]

    def test_guides_are_not_excluded(self):
        patterns = self.config["exclude_patterns"]
        for page in ("design/design.md", "design/transport.md", "design/transport-migration.md"):
            assert not any(fnmatch.fnmatchcase(page, pattern) for pattern in patterns), page

    def test_guides_are_linked(self):
        blocks = re.findall(r"(?m)^\.\. toctree::\s*\n((?:[ \t]+[^\n]*\n|\n)*)", self.index)
        links = {
            line.strip()
            for block in blocks
            for line in block.splitlines()
            if line.strip() and not line.strip().startswith(":")
        }
        assert {"design/design", "design/transport", "design/transport-migration"} <= links

    def test_navigation_warnings_not_suppressed(self):
        ignored = self.config.get("suppress_warnings", [])
        assert not any(fnmatch.fnmatchcase("toc.not_included", item) for item in ignored)

    def test_code_fences_and_heading_link_build_without_warnings(self):
        # This real Sphinx build catches missing lexer registration and missing
        # MyST heading slugs, without unrelated external-tool resource setup.
        with TemporaryDirectory() as temp:
            root = Path(temp)
            source = root / "source"
            source.mkdir()
            (source / "index.md").write_text(
                "# Fixture\n\n```{toctree}\ntransport\n```\n\n"
                "[Migration](transport.md#native-iceoryx2-adapter-and-migration)\n\n"
                "```rust,ignore\nlet fixture = 1;\n```\n\n"
                "```mermaid\ngraph LR\nA --> B\n```\n"
            )
            (source / "transport.md").write_text(
                "# Transport\n\n## Native iceoryx2 adapter and migration\n\nFixture.\n"
            )
            warnings = StringIO()
            app = Sphinx(
                str(source),
                str(self.conf_path.parent),
                str(root / "html"),
                str(root / "doctrees"),
                "html",
                confoverrides={"extensions": ["myst_parser"], "templates_path": []},
                status=StringIO(),
                warning=warnings,
                freshenv=True,
                warningiserror=True,
            )
            app.build(force_all=True)
            assert warnings.getvalue() == ""
            assert app.statuscode == 0
            assert 'id="native-iceoryx2-adapter-and-migration"' in (root / "html/transport.html").read_text()


if __name__ == "__main__":
    unittest.main()
