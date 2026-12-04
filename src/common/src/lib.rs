/*
 * SPDX-License-Identifier: Apache-2.0
 * SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)
 *
 * See the NOTICE file(s) distributed with this work for additional
 * information regarding copyright ownership.
 *
 * This program and the accompanying materials are made available under the
 * terms of the Apache License Version 2.0 which is available at
 * https://www.apache.org/licenses/LICENSE-2.0
 */

//! Shared types and utilities for the fault-lib ecosystem.
//!
//! This crate provides the foundational types used by both the reporter side
//! (`fault_lib`) and the Diagnostic Fault Manager side (`dfm_lib`):
//!
//! - **Fault model** — [`FaultId`], [`FaultDescriptor`](fault::FaultDescriptor),
//!   [`FaultRecord`](fault::FaultRecord), severity levels, lifecycle stages,
//!   and compliance tags (see [`fault`]).
//! - **Catalog** — [`FaultCatalog`](catalog::FaultCatalog) and its builder for
//!   loading fault definitions from JSON or code.
//! - **Debounce** — IPC-safe duration type and debounce strategies
//!   (`CountWithinWindow`, `HoldTime`, `EdgeWithCooldown`) in [`debounce`].
//! - **Configuration** — reset/aging policies and per-report options
//!   ([`config`]).
//! - **Transport data** — bounded strings, vectors, and the `DiagnosticEvent`
//!   envelope used by reporter and DFM transports.
//!
//! The default `iceoryx2` feature keeps the native containers and shared-memory
//! payloads. Disabling default features uses portable bounded values instead.
//! Use the `common` conversion helpers in code shared between builds. Catalog
//! JSON and its canonical digest are the same in both.

#![warn(missing_docs)]

extern crate alloc;

/// Inline bounded values for builds without iceoryx2.
#[cfg(not(feature = "iceoryx2"))]
pub mod bounded;
/// Fault catalog construction and management.
pub mod catalog;
/// Reset/aging policies and per-report runtime options.
pub mod config;
/// Debounce strategies and IPC-safe duration type.
pub mod debounce;
/// Enabling condition types for fault detection gating.
pub mod enabling_condition;
/// Core fault model: IDs, descriptors, records, severities, lifecycle.
pub mod fault;
/// Source identification types for fleet-wide fault attribution.
pub mod ids;
/// Well-known iceoryx2 service name constants.
#[cfg(feature = "iceoryx2")]
pub mod ipc_service_name;
/// IPC service type alias for iceoryx2.
#[cfg(feature = "iceoryx2")]
pub mod ipc_service_type;
/// IPC wire types for DFM query/clear request-response protocol.
#[cfg(feature = "iceoryx2")]
pub mod query_protocol;
/// Error types returned by fault sink implementations.
pub mod sink_error;
/// Fixed-size string types, metadata vectors, and the `DiagnosticEvent` envelope.
pub mod types;

pub use config::{ReportOptions, ResetPolicy};
pub use enabling_condition::{EnablingConditionNotification, EnablingConditionStatus};
pub use fault::FaultId;
pub use ids::SourceId;
pub use types::{to_static_long_string, to_static_short_string};
