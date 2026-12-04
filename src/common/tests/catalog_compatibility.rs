// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)
#![allow(clippy::unwrap_used)]

use common::catalog::{FaultCatalogBuilder, FaultCatalogConfig};

#[test]
fn milestone_a_fault_id_json_is_unchanged() {
    use common::fault::FaultId;
    let cases = [
        (FaultId::Numeric(42), r#"{"Numeric":42}"#),
        (
            FaultId::Text(common::to_static_short_string("sensor.failed").unwrap()),
            r#"{"Text":"sensor.failed"}"#,
        ),
        (
            FaultId::Uuid([0; 16]),
            r#"{"Uuid":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]}"#,
        ),
    ];
    for (id, expected) in cases {
        assert_eq!(serde_json::to_string(&id).unwrap(), expected);
        assert_eq!(serde_json::from_str::<FaultId>(expected).unwrap(), id);
    }
}

#[test]
fn milestone_a_catalog_json_and_hash_are_unchanged() {
    let expected: serde_json::Value =
        serde_json::from_str(include_str!("data/milestone_a_catalog_golden.json")).unwrap();
    let mut actual = Vec::new();
    for (name, input) in [
        ("hvac", include_str!("data/hvac_milestone_a.json")),
        ("ivi", include_str!("data/ivi_milestone_a.json")),
    ] {
        let config: FaultCatalogConfig = serde_json::from_str(input).unwrap();
        let canonical = serde_json::to_string(&config).unwrap();
        let catalog = FaultCatalogBuilder::new()
            .cfg_struct(config)
            .unwrap()
            .build();
        actual.push(serde_json::json!({
            "name": name, "canonical": canonical, "digest": catalog.config_hash()
        }));
    }
    assert_eq!(serde_json::Value::Array(actual), expected);
}
