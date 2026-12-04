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

#[cfg(feature = "iceoryx2")]
use iceoryx2::prelude::ZeroCopySend;
#[cfg(feature = "iceoryx2")]
pub(crate) use iceoryx2_bb_container::{
    string::{StaticString as DomainString, StringModificationError},
    vector::StaticVec as DomainVec,
};

#[cfg(not(feature = "iceoryx2"))]
pub(crate) use crate::bounded::{
    BoundedString as DomainString, BoundedStringError as StringModificationError,
    BoundedVec as DomainVec,
};
use crate::{enabling_condition::EnablingConditionStatus, fault::FaultRecord};

/// IPC-safe fixed-size string (64 bytes).
pub type ShortString = DomainString<64>;
/// Capacity of [`LongString`] — the const-generic bound passed to `StaticString`.
pub const LONG_STRING_CAPACITY: usize = 128;
/// IPC-safe fixed-size string (128 bytes).
pub type LongString = DomainString<LONG_STRING_CAPACITY>;
/// Fixed-capacity key-value metadata vector (max 8 entries).
pub type MetadataVec = DomainVec<(ShortString, ShortString), 8>;
/// Fixed-capacity vector for SHA-256 hash bytes (32 bytes).
pub type Sha256Vec = DomainVec<u8, 32>;

/// Envelope for diagnostic events sent from the application to the DFM.
///
/// The default iceoryx2 backend sends this type directly over shared memory,
/// which requires keeping every variant inline.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
#[cfg_attr(feature = "iceoryx2", derive(ZeroCopySend))]
#[repr(C)]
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
/// Returns [`StringModificationError`] if the input exceeds 64 bytes.
pub fn to_static_short_string<T: AsRef<[u8]>>(
    input: T,
) -> Result<ShortString, StringModificationError> {
    ShortString::try_from(input.as_ref())
}

/// Convert a byte-like value into a [`LongString`] (128-byte static string).
///
/// # Errors
///
/// Returns [`StringModificationError`] if the input exceeds 128 bytes.
pub fn to_static_long_string<T: AsRef<[u8]>>(
    input: T,
) -> Result<LongString, StringModificationError> {
    LongString::try_from(input.as_ref())
}
