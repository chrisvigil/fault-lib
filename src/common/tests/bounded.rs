// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

#![allow(clippy::unwrap_used)]

use common::bounded::{BoundedString, BoundedStringError, BoundedVec, CapacityError};

#[test]
fn bounded_strings_enforce_utf8_byte_limits() {
    assert!(BoundedString::<64>::try_from("a".repeat(64).as_str()).is_ok());
    assert!(BoundedString::<64>::try_from("a".repeat(65).as_str()).is_err());
    assert!(BoundedString::<64>::try_from("é".repeat(32).as_str()).is_ok());
    assert!(BoundedString::<64>::try_from("é".repeat(33).as_str()).is_err());
    assert_eq!(
        BoundedString::<64>::try_from(&[0xff][..]),
        Err(BoundedStringError::InvalidUtf8)
    );
    assert!(BoundedString::<128>::try_from("a".repeat(128).as_str()).is_ok());
    assert_eq!(
        BoundedString::<128>::try_from("a".repeat(129).as_str()),
        Err(BoundedStringError::Capacity(CapacityError {
            capacity: 128,
            attempted: 129
        }))
    );
    let empty = BoundedString::<64>::new();
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
    assert_eq!(empty.capacity(), 64);
    let text = BoundedString::<64>::try_from("é").unwrap();
    assert_eq!(text.as_str(), "é");
    assert_eq!(text.as_bytes(), &[0xc3, 0xa9]);
    assert_eq!(text.to_string(), "é");
}

#[test]
fn bounded_vectors_reject_growth_without_mutation() {
    let mut values = BoundedVec::<u8, 2>::new();
    assert!(values.is_empty());
    assert_eq!(values.capacity(), 2);
    values.push(1).unwrap();
    values.push(2).unwrap();
    assert_eq!(values.len(), 2);
    assert!(values.is_full());
    assert_eq!(
        values.push(3),
        Err(CapacityError {
            capacity: 2,
            attempted: 3
        })
    );
    assert_eq!(values.as_slice(), &[1, 2]);
    assert_eq!(values.iter().copied().collect::<Vec<_>>(), vec![1, 2]);
    assert_eq!(
        (&values).into_iter().copied().collect::<Vec<_>>(),
        vec![1, 2]
    );
    assert_eq!(BoundedVec::<u8, 2>::try_from(&[1, 2][..]).unwrap(), values);
    assert!(BoundedVec::<u8, 2>::try_from(&[1, 2, 3][..]).is_err());
    assert!(BoundedVec::<u8, 8>::try_from(&[0; 8][..]).is_ok());
    assert!(BoundedVec::<u8, 8>::try_from(&[0; 9][..]).is_err());
    assert!(BoundedVec::<u8, 32>::try_from(&[0; 32][..]).is_ok());
    assert!(BoundedVec::<u8, 32>::try_from(&[0; 33][..]).is_err());
}

#[test]
fn bounded_serde_uses_strings_and_sequences_and_rejects_overflow() {
    let text = BoundedString::<3>::try_from("abc").unwrap();
    assert_eq!(serde_json::to_string(&text).unwrap(), r#""abc""#);
    assert_eq!(
        serde_json::from_str::<BoundedString<3>>(r#""abc""#).unwrap(),
        text
    );
    assert!(serde_json::from_str::<BoundedString<3>>(r#""abcd""#).is_err());
    let values = BoundedVec::<u8, 2>::try_from(&[1, 2][..]).unwrap();
    assert_eq!(serde_json::to_string(&values).unwrap(), "[1,2]");
    assert_eq!(
        serde_json::from_str::<BoundedVec<u8, 2>>("[1,2]").unwrap(),
        values
    );
    assert!(serde_json::from_str::<BoundedVec<u8, 2>>("[1,2,3]").is_err());
}
