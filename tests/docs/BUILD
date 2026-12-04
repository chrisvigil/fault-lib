# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

load("@rules_python//python:defs.bzl", "py_test")

py_test(
    name = "runfiles_resources_test",
    size = "small",
    srcs = ["test_runfiles_resources.py"],
    main = "test_runfiles_resources.py",
    deps = [
        "@score_docs_as_code//src/find_runfiles",
        "@score_docs_as_code//src/extensions:score_plantuml",
        "@score_docs_as_code//src/extensions/score_layout",
        "@score_docs_as_code//src/extensions/score_metamodel",
    ],
)

py_test(
    name = "docs_config_test",
    size = "small",
    srcs = ["test_docs_config.py"],
    main = "test_docs_config.py",
    data = ["//:docs_config_test_inputs"],
    deps = [
        "@rules_python//python/runfiles",
        "@score_docs_as_code//src/extensions/score_layout",
    ],
)
