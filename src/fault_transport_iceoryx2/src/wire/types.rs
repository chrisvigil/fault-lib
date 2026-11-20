// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)
use super::{WireEnablingConditionStatus, WireFaultRecord};
use iceoryx2::prelude::ZeroCopySend;
use iceoryx2_bb_container::vector::{StaticVec, Vector};

/// Length-delimited wire bytes; UTF-8 validation belongs to the decoder.
#[derive(Debug, Clone, ZeroCopySend)]
#[repr(C)]
pub struct WireString<const N: usize> {
    bytes: StaticVec<u8, N>,
}
impl<const N: usize> WireString<N> {
    /// Empty native byte string.
    #[must_use]
    pub fn new() -> Self {
        Self {
            bytes: StaticVec::new(),
        }
    }
    /// Explicitly lossy query conversion, preserving a UTF-8 boundary.
    ///
    /// # Errors
    /// Returns an error if bounded byte construction fails.
    pub fn from_str_truncated(text: &str) -> Result<Self, common::bounded::CapacityError> {
        let mut end = text.len().min(N);
        while !text.is_char_boundary(end) {
            end = end.saturating_sub(1);
        }
        Self::try_from(text.get(..end).unwrap_or_default().as_bytes())
    }
    /// Borrow initialized bytes, without any text interpretation.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.bytes.as_slice()
    }
    /// Initialized byte count.
    #[must_use]
    pub fn len(&self) -> usize {
        self.bytes.len()
    }
    /// Whether the payload is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}
impl<const N: usize> Default for WireString<N> {
    fn default() -> Self {
        Self::new()
    }
}
impl<const N: usize> core::fmt::Display for WireString<N> {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(&alloc::string::String::from_utf8_lossy(self.as_bytes()))
    }
}
impl<const N: usize> TryFrom<&[u8]> for WireString<N> {
    type Error = common::bounded::CapacityError;
    fn try_from(value: &[u8]) -> Result<Self, Self::Error> {
        StaticVec::try_from(value)
            .map(|bytes| Self { bytes })
            .map_err(|_| Self::Error {
                capacity: N,
                attempted: value.len(),
            })
    }
}
impl<const N: usize> TryFrom<&str> for WireString<N> {
    type Error = common::bounded::CapacityError;
    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::try_from(value.as_bytes())
    }
}
pub type WireShortString = WireString<64>;
pub type WireLongString = WireString<128>;
pub type WireMetadataVec = StaticVec<(WireShortString, WireShortString), 8>;
pub type WireSha256Vec = StaticVec<u8, 32>;

#[derive(Debug, Clone, ZeroCopySend)]
#[repr(C)]
#[allow(clippy::large_enum_variant)]
pub enum WireDiagnosticEvent {
    Hash((WireLongString, WireSha256Vec)),
    Fault((WireLongString, WireFaultRecord)),
    EnablingConditionRegister(WireShortString),
    EnablingConditionStatusChange((WireShortString, WireEnablingConditionStatus)),
}
