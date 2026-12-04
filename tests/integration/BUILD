# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)
#
# See the NOTICE file(s) distributed with this work for additional
# information regarding copyright ownership.
#
# This program and the accompanying materials are made available under the
# terms of the Apache License Version 2.0 which is available at
# https://www.apache.org/licenses/LICENSE-2.0

load("@rules_rust//rust:defs.bzl", "rust_test")

filegroup(
    name = "integration_srcs",
    srcs = glob(["src/**/*.rs"]),
)

# This suite includes native query tests. The standalone custom-sink fixture
# is the end-to-end entry point when iceoryx2 is disabled.
rust_test(
    name = "tests",
    srcs = [":integration_srcs"],
    edition = "2024",
    target_compatible_with = select({
        "//:with_iceoryx2": [],
        "//conditions:default": ["@platforms//:incompatible"],
    }),
    deps = [
        "//src/common",
        "//src/dfm_lib",
        "//src/fault_lib",
        "@score_fault_lib_crates//:tracing",
        "@score_fault_lib_crates//:tracing-subscriber",
        "@score_fault_lib_crates//:serde_json",
        "@score_fault_lib_crates//:serial_test",
        "@score_fault_lib_crates//:tempfile",
    ],
)

rust_test(
    name = "default_reporting",
    srcs = ["tests/default_reporting.rs"],
    edition = "2024",
    tags = ["exclusive"],
    target_compatible_with = select({
        "//:with_iceoryx2": [],
        "//conditions:default": ["@platforms//:incompatible"],
    }),
    deps = [
        "//src/common",
        "//src/dfm_lib",
        "//src/fault_lib",
        "@score_fault_lib_crates//:tempfile",
    ],
)
