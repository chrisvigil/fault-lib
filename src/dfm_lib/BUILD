# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)
#
# See the NOTICE file(s) distributed with this work for additional
# information regarding copyright ownership.
#
# This program and the accompanying materials are made available under the
# terms of the Apache License Version 2.0 which is available at
# https://www.apache.org/licenses/LICENSE-2.0

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

filegroup(
    name = "dfm_lib_srcs",
    srcs = glob(["src/**/*.rs"]),
)

CORE_DEPS = [
    "//src/common",
    "@score_fault_lib_crates//:rust_kvs",
    "@score_fault_lib_crates//:serde_json",
    "@score_fault_lib_crates//:thiserror",
    "@score_fault_lib_crates//:tracing",
]

rust_library(
    name = "dfm_lib_core",
    srcs = [":dfm_lib_srcs"],
    crate_name = "dfm_lib",
    edition = "2024",
    visibility = ["//visibility:public"],
    deps = CORE_DEPS,
)

rust_library(
    name = "dfm_lib_reporting_native",
    srcs = [":dfm_lib_srcs"],
    crate_features = ["iceoryx2-reporting"],
    crate_name = "dfm_lib",
    edition = "2024",
    visibility = ["//visibility:public"],
    deps = CORE_DEPS + ["//src/fault_transport_iceoryx2:dfm"],
)

rust_library(
    name = "dfm_lib_query_native",
    srcs = [":dfm_lib_srcs"],
    crate_features = ["iceoryx2-query"],
    crate_name = "dfm_lib",
    edition = "2024",
    visibility = ["//visibility:public"],
    deps = CORE_DEPS + ["//src/fault_transport_iceoryx2:query"],
)

rust_library(
    name = "dfm_lib",
    srcs = [":dfm_lib_srcs"],
    crate_features = [
        "iceoryx2-reporting",
        "iceoryx2-query",
    ],
    crate_name = "dfm_lib",
    edition = "2024",
    visibility = ["//visibility:public"],
    deps = CORE_DEPS + ["//src/fault_transport_iceoryx2:dfm_query"],
)

rust_test(
    name = "core_tests",
    srcs = [":dfm_lib_srcs"],
    edition = "2024",
    visibility = ["//tests/transport_matrix:__pkg__"],
    deps = CORE_DEPS + [
        "@score_fault_lib_crates//:mockall",
        "@score_fault_lib_crates//:serial_test",
    ],
)

rust_test(
    name = "tests",
    srcs = [":dfm_lib_srcs"],
    crate_features = [
        "iceoryx2-reporting",
        "iceoryx2-query",
    ],
    edition = "2024",
    tags = ["exclusive"],
    deps = CORE_DEPS + [
        "//src/fault_transport_iceoryx2:dfm_query",
        "@score_fault_lib_crates//:mockall",
        "@score_fault_lib_crates//:serial_test",
    ],
)

rust_binary(
    name = "dfm",
    srcs = ["examples/dfm.rs"],
    edition = "2024",
    deps = [
        ":dfm_lib",
        "//src/common",
        "@score_fault_lib_crates//:tempfile",
        "@score_fault_lib_crates//:tracing",
        "@score_fault_lib_crates//:tracing-subscriber",
    ],
)

rust_binary(
    name = "sovd_fm",
    srcs = ["examples/sovd_fault_manager.rs"],
    edition = "2024",
    deps = [
        ":dfm_lib",
        "//src/common",
        "@score_fault_lib_crates//:tempfile",
    ],
)
