# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

"""Regressions for manifest-only docs tools and their resource consumers."""

import json
import os
import shlex
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
from unittest.mock import patch

import score_layout
import score_plantuml
from score_metamodel.external_needs import connect_external_needs

from src import find_runfiles


class ResourcesTest(unittest.TestCase):
    def setUp(self):
        self.tmp = TemporaryDirectory(prefix="docs resources ")
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.environment = patch.dict(os.environ, {}, clear=True)
        self.environment.start()
        self.addCleanup(self.environment.stop)
        self.entries = {}

    def resource(self, logical, content="fixture"):
        physical = self.root / "physical resources" / logical
        physical.parent.mkdir(parents=True, exist_ok=True)
        physical.write_text(content)
        self.entries[logical] = physical
        return physical

    def manifest(self):
        manifest = self.root / "tool resources.MANIFEST"
        manifest.write_text("".join(f"{k} {v}\n" for k, v in self.entries.items()))
        os.environ["RUNFILES_MANIFEST_FILE"] = str(manifest)

    def resolve(self, logical, **kwargs):
        assert hasattr(find_runfiles, "resolve_resource"), "patched resource resolver is missing"
        return find_runfiles.resolve_resource(logical, **kwargs)

    def test_manifest_only_uses_own_resources(self):
        logical = "score_process+/needs_json/_build/needs/needs.json"
        physical = self.resource(logical, '{"owner":"this tool"}')
        self.manifest()
        assert self.resolve(logical) == physical
        assert json.loads(self.resolve(logical).read_text())["owner"] == "this tool"

    def test_directory_mode(self):
        logical = "score_docs_as_code+/src/plantuml"
        physical = self.resource(logical)
        os.environ["RUNFILES_DIR"] = str(self.root / "physical resources")
        assert self.resolve(logical) == physical

    def test_ide_fallback_without_bazel(self):
        physical = self.resource("ide/plantuml")
        assert self.resolve("score_docs_as_code+/src/plantuml", fallback=physical) == physical

    def test_missing_bazel_resource_does_not_use_ide(self):
        stale = self.resource("ide/stale")
        self.manifest()
        message = None
        try:
            self.resolve("score_process+/missing.json", fallback=stale)
        except FileNotFoundError as error:
            message = str(error)
        assert message is not None, "Missing Bazel resource incorrectly used the IDE fallback"
        assert "missing" in message

    def test_space_in_manifest_path(self):
        logical = "score_docs_as_code+/src/assets/css/score.css"
        physical = self.resource(logical, "body { color: black; }")
        self.manifest()
        assert self.resolve(logical).read_text() == "body { color: black; }"
        assert self.resolve(logical) == physical

    def test_static_path_without_directory_manifest_entry(self):
        logical = "score_docs_as_code+/src/assets/css/score.css"
        physical = self.resource(logical)
        self.manifest()
        assert self.resolve(logical).parent.parent == physical.parent.parent

    def test_standalone_docs_repository(self):
        physical = self.resource("_main/src/plantuml")
        self.manifest()
        assert self.resolve("score_docs_as_code+/src/plantuml") == physical

    def test_plantuml_setup(self):
        physical = self.resource("score_docs_as_code+/src/plantuml")
        self.manifest()
        app = SimpleNamespace(config=SimpleNamespace())
        score_plantuml.setup(app)
        assert shlex.split(app.config.plantuml) == [str(physical)]
        assert app.config.plantuml_output_format == "svg_obj"

    def test_layout_setup(self):
        css = ("score.css", "score_needs.css", "score_design.css")
        for name in css:
            anchor = self.resource(f"score_docs_as_code+/src/assets/css/{name}")
        self.manifest()
        config = SimpleNamespace(html_static_path=[])
        app = SimpleNamespace(config=config, add_css_file=lambda *_args, **_kwargs: None)
        score_layout.update_config(app, config)
        assert config.html_static_path == [str(anchor.parent.parent)]
        for name in css:
            assert (Path(config.html_static_path[0]) / "css" / name).is_file()

    def test_external_needs_configuration(self):
        logical = "score_process+/needs_json/_build/needs/needs.json"
        physical = self.resource(
            logical,
            json.dumps(
                {
                    "project_prefix": "PROCESS_",
                    "project_url": "https://example.test/process",
                }
            ),
        )
        self.manifest()
        config = SimpleNamespace(
            external_needs_source='["@score_process//:needs_json"]',
            needs_external_needs=[],
            allowed_external_prefixes=[],
        )
        with patch("score_metamodel.external_needs.extend_needs_json_exporter"):
            connect_external_needs(SimpleNamespace(config=config), config)
        assert config.needs_external_needs == [
            {"id_prefix": "PROCESS_", "base_url": "https://example.test/process/main", "json_path": physical}
        ]
        assert config.allowed_external_prefixes == ["PROCESS_"]


if __name__ == "__main__":
    unittest.main()
