// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

#![allow(clippy::unwrap_used)]

use common::{
    fault::{ComplianceTag, ComplianceVec},
    types::{MetadataVec, Sha256Vec, ShortString, to_static_long_string, to_static_short_string},
};

#[test]
fn strings_keep_native_capacity_and_character_rules() {
    assert!(to_static_short_string([b'x'; 64]).is_ok());
    assert!(to_static_short_string([b'x'; 65]).is_err());
    assert!(to_static_long_string([b'x'; 128]).is_ok());
    assert!(to_static_long_string([b'x'; 129]).is_err());
    assert!(to_static_short_string("é").is_err());
    assert!(to_static_short_string(b"a\0b").is_err());
    assert!(serde_json::from_str::<ShortString>(r#""é""#).is_err());
    assert!(serde_json::from_str::<ShortString>(r#""a\u0000b""#).is_err());
    assert_eq!(
        to_static_short_string(b"a\n\x01\"").unwrap().to_string(),
        r#"a\n\x01""#
    );
}

#[test]
fn vectors_reject_overflow_without_truncating() {
    let tag = ComplianceTag::SafetyCritical;
    let key = to_static_short_string("key").unwrap();
    assert!(ComplianceVec::try_from(&[tag; 8][..]).is_ok());
    assert!(ComplianceVec::try_from(&[tag; 9][..]).is_err());
    assert!(MetadataVec::try_from(&[(key, key); 8][..]).is_ok());
    assert!(MetadataVec::try_from(&[(key, key); 9][..]).is_err());
    assert!(Sha256Vec::try_from(&[0xAA; 32][..]).is_ok());
    assert!(Sha256Vec::try_from(&[0xAA; 33][..]).is_err());
}
