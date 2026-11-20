# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)
load("@rules_python//python:defs.bzl", "py_test")
load("@rules_rust//rust:defs.bzl", "rust_test")

rust_test(
    name = "consumer_core_tests",
    srcs = ["//tests/fixtures/custom_transport:src/lib.rs"],
    edition = "2024",
    deps = [
        "//src/common",
        "//src/dfm_lib:dfm_lib_core",
        "//src/fault_lib:fault_lib_core",
    ],
)

test_suite(
    name = "core_tests",
    tests = [
        ":consumer_core_tests",
        "//src/dfm_lib:core_tests",
        "//src/fault_lib:core_tests",
        "//tests/integration:core_tests",
    ],
)

rust_test(
    name = "reporting_only_tests",
    srcs = ["//tests/fixtures/custom_transport:src/lib.rs"],
    edition = "2024",
    deps = [
        "//src/common",
        "//src/dfm_lib:dfm_lib_reporting_native",
        "//src/fault_lib",
    ],
)

rust_test(
    name = "query_only_tests",
    srcs = ["//tests/fixtures/custom_transport:src/lib.rs"],
    crate_features = ["native-query"],
    edition = "2024",
    tags = ["exclusive"],
    deps = [
        "//src/common",
        "//src/dfm_lib:dfm_lib_query_native",
        "//src/fault_lib:fault_lib_core",
        "@score_fault_lib_crates//:tempfile",
    ],
)

genquery(
    name = "reporter_core_deps",
    expression = 'kind("rust_library", deps(//src/fault_lib:fault_lib_core))',
    scope = ["//src/fault_lib:fault_lib_core"],
)

genquery(
    name = "dfm_core_deps",
    expression = 'kind("rust_library", deps(//src/dfm_lib:dfm_lib_core))',
    scope = ["//src/dfm_lib:dfm_lib_core"],
)

py_test(
    name = "dependency_graph_tests",
    srcs = ["check_dependency_graphs_test.py"],
    args = [
        "$(location :reporter_core_deps)",
        "$(location :dfm_core_deps)",
    ],
    data = [
        ":dfm_core_deps",
        ":reporter_core_deps",
    ],
    main = "check_dependency_graphs_test.py",
)
