# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

load("@rules_rust//rust:defs.bzl", "rust_test")

rust_test(
    name = "tests",
    srcs = ["src/lib.rs"],
    edition = "2024",
    deps = [
        "//src/common",
        "//src/dfm_lib",
        "//src/fault_lib",
        "@score_fault_lib_crates//:tempfile",
    ],
)
