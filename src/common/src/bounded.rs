// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

//! Middleware-independent, inline bounded values.

use core::{fmt, ops::Deref, slice};

use arrayvec::{ArrayString, ArrayVec};
use serde::{Deserialize, Deserializer, Serialize};

/// Rejected growth; the previous value remains unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("capacity {capacity} exceeded by attempted length {attempted}")]
pub struct CapacityError {
    /// Maximum number of bytes or elements.
    pub capacity: usize,
    /// Requested number of bytes or elements.
    pub attempted: usize,
}

/// Invalid bounded string construction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BoundedStringError {
    /// The UTF-8 byte length exceeds capacity.
    #[error(transparent)]
    Capacity(#[from] CapacityError),
    /// Input contains NUL or a non-ASCII byte.
    #[error("only non-NUL ASCII bytes are supported")]
    InvalidCharacter,
}

/// An inline bounded string with the native backend's character rules.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct BoundedString<const N: usize>(ArrayString<N>);

impl<const N: usize> BoundedString<N> {
    /// Construct an empty string.
    #[must_use]
    pub fn new() -> Self {
        Self(ArrayString::new())
    }
    /// Construct from bytes, with the same capacity and character checks as `TryFrom`.
    ///
    /// # Errors
    ///
    /// Returns an error for oversized input, NUL or non-ASCII bytes.
    pub fn from_bytes(value: &[u8]) -> Result<Self, BoundedStringError> {
        Self::try_from(value)
    }
    /// Borrow the UTF-8 content.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
    /// Borrow the UTF-8 bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.as_str().as_bytes()
    }
    /// Content length in bytes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }
    /// Whether the string is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// Maximum byte length.
    #[must_use]
    pub fn capacity(&self) -> usize {
        N
    }
}

impl<const N: usize> TryFrom<&str> for BoundedString<N> {
    type Error = BoundedStringError;
    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::try_from(value.as_bytes())
    }
}

impl<const N: usize> TryFrom<&[u8]> for BoundedString<N> {
    type Error = BoundedStringError;
    fn try_from(value: &[u8]) -> Result<Self, Self::Error> {
        if value.len() > N {
            return Err(CapacityError {
                capacity: N,
                attempted: value.len(),
            }
            .into());
        }
        let text = core::str::from_utf8(value).map_err(|_| BoundedStringError::InvalidCharacter)?;
        if !text.is_ascii() || value.contains(&0) {
            return Err(BoundedStringError::InvalidCharacter);
        }
        ArrayString::try_from(text).map(Self).map_err(|_| {
            CapacityError {
                capacity: N,
                attempted: value.len(),
            }
            .into()
        })
    }
}

impl<'de, const N: usize> Deserialize<'de> for BoundedString<N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = alloc::string::String::deserialize(deserializer)?;
        Self::try_from(value.as_str()).map_err(serde::de::Error::custom)
    }
}

impl<const N: usize> AsRef<str> for BoundedString<N> {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl<const N: usize> fmt::Display for BoundedString<N> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for &byte in self.as_bytes() {
            match byte {
                b'\t' => formatter.write_str("\\t")?,
                b'\r' => formatter.write_str("\\r")?,
                b'\n' => formatter.write_str("\\n")?,
                b'\x20'..=b'\x7f' => fmt::Write::write_char(formatter, char::from(byte))?,
                _ => write!(formatter, "\\x{byte:02x}")?,
            }
        }
        Ok(())
    }
}

/// A vector with inline storage and fallible growth.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BoundedVec<T, const N: usize>(ArrayVec<T, N>);

impl<T, const N: usize> BoundedVec<T, N> {
    /// Construct an empty vector.
    #[must_use]
    pub fn new() -> Self {
        Self(ArrayVec::new())
    }
    /// Append one element without changing the vector on overflow.
    ///
    /// # Errors
    /// Returns a capacity error when the vector is full.
    pub fn push(&mut self, value: T) -> Result<(), CapacityError> {
        self.0.try_push(value).map_err(|_| CapacityError {
            capacity: N,
            attempted: N.saturating_add(1),
        })
    }
    /// Borrow the initialized elements.
    #[must_use]
    pub fn as_slice(&self) -> &[T] {
        self.0.as_slice()
    }
    /// Iterate over initialized elements.
    pub fn iter(&self) -> slice::Iter<'_, T> {
        self.as_slice().iter()
    }
    /// Number of initialized elements.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }
    /// Whether the vector is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// Whether the vector is at capacity.
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.0.is_full()
    }
    /// Maximum element count.
    #[must_use]
    pub fn capacity(&self) -> usize {
        N
    }
}

impl<T, const N: usize> Default for BoundedVec<T, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T, const N: usize> Deref for BoundedVec<T, N> {
    type Target = [T];

    fn deref(&self) -> &Self::Target {
        self.as_slice()
    }
}

impl<T: Clone, const N: usize> TryFrom<&[T]> for BoundedVec<T, N> {
    type Error = CapacityError;
    fn try_from(value: &[T]) -> Result<Self, Self::Error> {
        if value.len() > N {
            return Err(CapacityError {
                capacity: N,
                attempted: value.len(),
            });
        }
        let mut result = Self::new();
        for element in value {
            result.push(element.clone())?;
        }
        Ok(result)
    }
}

impl<'a, T, const N: usize> IntoIterator for &'a BoundedVec<T, N> {
    type Item = &'a T;
    type IntoIter = slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}
