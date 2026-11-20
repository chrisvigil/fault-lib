// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)
#![allow(clippy::unwrap_used)]

use common::{
    bounded::{BoundedString, BoundedStringError, BoundedVec},
    config::ReportOptions,
    fault::{ComplianceTag, ComplianceVec, FaultId},
    types::{
        LongString, MetadataVec, Sha256Vec, ShortString, to_static_long_string,
        to_static_short_string,
    },
};

#[test]
fn public_domain_aliases_are_neutral() {
    let _: BoundedString<64> = ShortString::new();
    let _: BoundedString<128> = LongString::new();
    let _: BoundedVec<(ShortString, ShortString), 8> = MetadataVec::new();
    let _: BoundedVec<u8, 32> = Sha256Vec::new();
    let _: BoundedVec<ComplianceTag, 8> = ComplianceVec::new();
    let _: Result<ShortString, BoundedStringError> = to_static_short_string("short");
    let _: Result<LongString, BoundedStringError> = to_static_long_string("long");
}

#[test]
fn domain_containers_reject_overflow_without_truncation() {
    let text = "é".repeat(32);
    let id = FaultId::Text(to_static_short_string(&text).unwrap());
    assert_eq!(
        serde_json::to_value(id).unwrap().get("Text").unwrap(),
        &text
    );
    assert!(to_static_short_string("é".repeat(33)).is_err());
    assert_eq!(to_static_long_string("é".repeat(64)).unwrap().len(), 128);
    assert!(to_static_long_string("é".repeat(65)).is_err());
    assert_eq!(
        to_static_short_string([0xff]),
        Err(BoundedStringError::InvalidUtf8)
    );
    let pair = (to_static_short_string(&text).unwrap(), ShortString::new());
    let mut options = ReportOptions::default();
    for _ in 0..8 {
        options.metadata.push(pair).unwrap();
        options
            .extra_compliance
            .push(ComplianceTag::LegalHold)
            .unwrap();
    }
    assert!(options.metadata.push(pair).is_err());
    assert_eq!(options.metadata.len(), 8);
    assert_eq!(
        options.metadata.as_slice().first().unwrap().0.as_str(),
        text
    );
    assert!(
        options
            .extra_compliance
            .push(ComplianceTag::LegalHold)
            .is_err()
    );
    assert_eq!(options.extra_compliance.len(), 8);
    assert!(Sha256Vec::try_from(&[0; 32][..]).is_ok());
    assert!(Sha256Vec::try_from(&[0; 33][..]).is_err());
}
