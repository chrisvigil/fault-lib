# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")

filegroup(
    name = "sources",
    srcs = glob(["src/**/*.rs"]),
)

NATIVE_DEPS = [
    "//src/common",
    "@score_fault_lib_crates//:iceoryx2",
    "@score_fault_lib_crates//:iceoryx2-bb-container",
    "@score_fault_lib_crates//:thiserror",
    "@score_fault_lib_crates//:tracing",
]

[
    rust_library(
        name = name,
        srcs = [":sources"],
        crate_features = features,
        crate_name = "fault_transport_iceoryx2",
        edition = "2024",
        visibility = ["//visibility:public"],
        deps = NATIVE_DEPS,
    )
    for name, features in [
        (
            "reporter",
            ["reporter"],
        ),
        (
            "dfm",
            ["dfm"],
        ),
        (
            "query",
            ["query"],
        ),
        (
            "dfm_query",
            [
                "dfm",
                "query",
            ],
        ),
    ]
]

rust_library(
    name = "fault_transport_iceoryx2",
    srcs = [":sources"],
    crate_features = [
        "reporter",
        "dfm",
        "query",
    ],
    crate_name = "fault_transport_iceoryx2",
    edition = "2024",
    visibility = ["//visibility:public"],
    deps = [
        "//src/common",
        "@score_fault_lib_crates//:iceoryx2",
        "@score_fault_lib_crates//:iceoryx2-bb-container",
        "@score_fault_lib_crates//:thiserror",
        "@score_fault_lib_crates//:tracing",
    ],
)

rust_test(
    name = "tests",
    srcs = [":sources"],
    crate_features = [
        "reporter",
        "dfm",
        "query",
    ],
    edition = "2024",
    deps = [
        "//src/common",
        "@score_fault_lib_crates//:iceoryx2",
        "@score_fault_lib_crates//:iceoryx2-bb-container",
        "@score_fault_lib_crates//:serial_test",
        "@score_fault_lib_crates//:thiserror",
        "@score_fault_lib_crates//:tracing",
    ],
)

rust_test(
    name = "codec_tests",
    srcs = ["tests/codec.rs"],
    edition = "2024",
    deps = [
        ":fault_transport_iceoryx2",
        "//src/common",
        "@score_fault_lib_crates//:iceoryx2-bb-container",
    ],
)
