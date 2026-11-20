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

use crate::bounded::{BoundedString, BoundedStringError, BoundedVec};

use crate::{enabling_condition::EnablingConditionStatus, fault::FaultRecord};

/// Bounded UTF-8 string (64 bytes).
pub type ShortString = BoundedString<64>;
/// Capacity of [`LongString`] in UTF-8 bytes.
pub const LONG_STRING_CAPACITY: usize = 128;
/// Bounded UTF-8 string (128 bytes).
pub type LongString = BoundedString<LONG_STRING_CAPACITY>;
/// Fixed-capacity key-value metadata vector (max 8 entries).
pub type MetadataVec = BoundedVec<(ShortString, ShortString), 8>;
/// Fixed-capacity vector for SHA-256 hash bytes (32 bytes).
pub type Sha256Vec = BoundedVec<u8, 32>;

/// Logical reporting envelope. Adapters own their separate wire representation.
/// Inline payloads keep queue storage bounded without per-event allocation.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum DiagnosticEvent {
    /// Catalog hash for handshake verification.
    Hash((LongString, Sha256Vec)),
    /// Fault record with its catalog identifier.
    Fault((LongString, FaultRecord)),
    /// Register a new enabling condition with the DFM.
    /// Payload: SOVD entity name used as the condition identifier.
    EnablingConditionRegister(ShortString),
    /// Report an enabling condition status change to the DFM.
    /// Payload: (condition id, new status).
    EnablingConditionStatusChange((ShortString, EnablingConditionStatus)),
}

/// Convert a byte-like value into a [`ShortString`] (64-byte static string).
///
/// # Errors
///
/// Returns [`BoundedStringError`] for invalid UTF-8 or input exceeding 64 bytes.
pub fn to_static_short_string<T: AsRef<[u8]>>(input: T) -> Result<ShortString, BoundedStringError> {
    ShortString::try_from(input.as_ref())
}

/// Convert a byte-like value into a [`LongString`] (128-byte static string).
///
/// # Errors
///
/// Returns [`BoundedStringError`] for invalid UTF-8 or input exceeding 128 bytes.
pub fn to_static_long_string<T: AsRef<[u8]>>(input: T) -> Result<LongString, BoundedStringError> {
    LongString::try_from(input.as_ref())
}
