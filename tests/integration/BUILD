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

# E2E integration tests exercising the full fault-lib → DFM pipeline
# without iceoryx2 IPC (in-process wiring only).
rust_test(
    name = "native_reporter_transport_tests",
    srcs = ["tests/native_reporter_transport.rs"],
    edition = "2024",
    # Default native services are shared with other test executables. serial(ipc)
    # only coordinates threads within this binary, not concurrent Bazel targets.
    tags = ["exclusive"],
    deps = [
        "//src/common",
        "//src/dfm_lib",
        "//src/fault_lib",
        "@score_fault_lib_crates//:serial_test",
        "@score_fault_lib_crates//:tempfile",
    ],
)

rust_test(
    name = "native_catalog_transport_tests",
    srcs = ["tests/native_catalog_transport.rs"],
    edition = "2024",
    deps = [
        "//src/common",
        "//src/fault_transport_iceoryx2",
        "@score_fault_lib_crates//:serial_test",
    ],
)

rust_test(
    name = "core_tests",
    srcs = [":integration_srcs"],
    edition = "2024",
    visibility = ["//tests/transport_matrix:__pkg__"],
    deps = [
        "//src/common",
        "//src/dfm_lib:dfm_lib_core",
        "//src/fault_lib:fault_lib_core",
        "@score_fault_lib_crates//:serde_json",
        "@score_fault_lib_crates//:serial_test",
        "@score_fault_lib_crates//:tempfile",
        "@score_fault_lib_crates//:tracing",
        "@score_fault_lib_crates//:tracing-subscriber",
    ],
)

rust_test(
    name = "tests",
    srcs = [":integration_srcs"],
    crate_features = [
        "native-reporting",
        "native-query",
    ],
    edition = "2024",
    tags = ["exclusive"],
    deps = [
        "//src/common",
        "//src/dfm_lib",
        "//src/fault_lib",
        "//src/fault_transport_iceoryx2:dfm_query",
        "@score_fault_lib_crates//:serde_json",
        "@score_fault_lib_crates//:serial_test",
        "@score_fault_lib_crates//:tempfile",
        "@score_fault_lib_crates//:tracing",
        "@score_fault_lib_crates//:tracing-subscriber",
    ],
)
