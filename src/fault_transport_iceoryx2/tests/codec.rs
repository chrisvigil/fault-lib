// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)
#![allow(clippy::unwrap_used)]

use common::{
    SourceId,
    fault::{FaultId, FaultRecord, IpcTimestamp, LifecyclePhase, LifecycleStage},
    types::{DiagnosticEvent, MetadataVec, to_static_long_string, to_static_short_string},
};
use fault_transport_iceoryx2::{
    codec::{CodecError, decode_event, encode_event},
    wire::*,
};
use iceoryx2_bb_container::vector::Vector;

#[test]
fn fault_reports_preserve_all_variants_and_bounded_payload_fields() {
    for id in [
        FaultId::Numeric(42),
        FaultId::Text(to_static_short_string("sensor.failed").unwrap()),
        FaultId::Uuid([7; 16]),
    ] {
        for (stage, expected_stage) in [
            (LifecycleStage::NotTested, "NotTested"),
            (LifecycleStage::PreFailed, "PreFailed"),
            (LifecycleStage::Failed, "Failed"),
            (LifecycleStage::PrePassed, "PrePassed"),
            (LifecycleStage::Passed, "Passed"),
        ] {
            for (phase, expected_phase) in [
                (LifecyclePhase::Init, "Init"),
                (LifecyclePhase::Running, "Running"),
                (LifecyclePhase::Suspend, "Suspend"),
                (LifecyclePhase::Resume, "Resume"),
                (LifecyclePhase::Shutdown, "Shutdown"),
            ] {
                let mut env_data = MetadataVec::new();
                for _ in 0..8 {
                    env_data
                        .push((
                            to_static_short_string("k".repeat(64)).unwrap(),
                            to_static_short_string("é".repeat(32)).unwrap(),
                        ))
                        .unwrap();
                }
                let record = FaultRecord {
                    id: id.clone(),
                    time: IpcTimestamp {
                        seconds_since_epoch: 123,
                        nanoseconds: 456,
                    },
                    source: SourceId {
                        entity: to_static_short_string("reporter").unwrap(),
                        ecu: (phase != LifecyclePhase::Init)
                            .then(|| to_static_short_string("ecu").unwrap()),
                        domain: (phase == LifecyclePhase::Running)
                            .then(|| to_static_short_string("domain").unwrap()),
                        sw_component: (phase != LifecyclePhase::Init)
                            .then(|| to_static_short_string("component").unwrap()),
                        instance: (phase == LifecyclePhase::Running)
                            .then(|| to_static_short_string("instance").unwrap()),
                    },
                    lifecycle_phase: phase,
                    lifecycle_stage: stage,
                    env_data,
                };
                let event = DiagnosticEvent::Fault((
                    to_static_long_string("p".repeat(128)).unwrap(),
                    record.clone(),
                ));
                let wire = encode_event(&event).unwrap();
                let WireDiagnosticEvent::Fault((path, payload)) = &wire else {
                    panic!("wrong wire variant");
                };
                assert_eq!(path.len(), 128);
                assert_eq!(payload.time.seconds_since_epoch, 123);
                assert_eq!(payload.time.nanoseconds, 456);
                assert_eq!(format!("{:?}", payload.lifecycle_phase), expected_phase);
                assert_eq!(format!("{:?}", payload.lifecycle_stage), expected_stage);
                match (&record.id, &payload.id) {
                    (FaultId::Numeric(_), WireFaultId::Numeric(value)) => assert_eq!(*value, 42),
                    (FaultId::Text(_), WireFaultId::Text(value)) => {
                        assert_eq!(value.as_bytes(), b"sensor.failed");
                    }
                    (FaultId::Uuid(_), WireFaultId::Uuid(value)) => assert_eq!(*value, [7; 16]),
                    _ => panic!("wrong encoded fault ID variant"),
                }
                assert_eq!(payload.source.entity.as_bytes(), b"reporter");
                if phase == LifecyclePhase::Init {
                    assert!(payload.source.ecu.is_none());
                    assert!(payload.source.sw_component.is_none());
                } else {
                    assert_eq!(payload.source.ecu.as_ref().unwrap().as_bytes(), b"ecu");
                    assert_eq!(
                        payload.source.sw_component.as_ref().unwrap().as_bytes(),
                        b"component"
                    );
                }
                if phase == LifecyclePhase::Running {
                    assert_eq!(
                        payload.source.domain.as_ref().unwrap().as_bytes(),
                        b"domain"
                    );
                    assert_eq!(
                        payload.source.instance.as_ref().unwrap().as_bytes(),
                        b"instance"
                    );
                } else {
                    assert!(payload.source.domain.is_none());
                    assert!(payload.source.instance.is_none());
                }
                assert_eq!(payload.env_data.len(), 8);
                assert_eq!(payload.env_data.first().unwrap().1.len(), 64);
                match decode_event(&wire).unwrap() {
                    DiagnosticEvent::Fault((path, decoded)) => {
                        assert_eq!(path.to_string(), "p".repeat(128));
                        assert_eq!(decoded, record);
                    }
                    _ => panic!("wrong decoded variant"),
                }
            }
        }
    }
}

#[test]
fn native_text_preserves_utf8_bytes_without_ascii_restriction() {
    let bytes = "é".repeat(32);
    let text = WireShortString::try_from(bytes.as_bytes()).unwrap();
    assert_eq!(text.len(), 64);
    assert_eq!(text.as_bytes(), bytes.as_bytes());
    assert!(WireShortString::try_from("é".repeat(33).as_bytes()).is_err());
}

#[test]
fn malformed_native_text_is_a_permanent_codec_error() {
    let text = WireShortString::try_from(&[0xff][..]).unwrap();
    assert!(matches!(
        decode_event(&WireDiagnosticEvent::EnablingConditionRegister(text)),
        Err(CodecError::InvalidUtf8)
    ));
}

#[test]
fn control_messages_preserve_ids_hashes_statuses_and_verdicts() {
    use common::{
        enabling_condition::{EnablingConditionNotification, EnablingConditionStatus},
        reporter_protocol::{CatalogVerificationRequest, CatalogVerificationResponse},
        types::Sha256Vec,
    };
    use fault_transport_iceoryx2::codec::{
        decode_catalog_request, decode_catalog_response, decode_notification,
        encode_catalog_request, encode_catalog_response, encode_notification,
    };
    let hash = Sha256Vec::try_from(&[9; 32][..]).unwrap();
    let request = CatalogVerificationRequest {
        request_id: 123,
        catalog_id: to_static_long_string("catalog").unwrap(),
        hash,
    };
    let wire = encode_catalog_request(&request).unwrap();
    assert_eq!(wire.request_id, 123);
    assert_eq!(wire.catalog_id.as_bytes(), b"catalog");
    assert_eq!(wire.hash.as_slice(), &[9; 32]);
    let decoded = decode_catalog_request(&wire).unwrap();
    assert_eq!(decoded.catalog_id, request.catalog_id);
    assert_eq!(decoded.hash.as_slice(), &[9; 32]);
    let event = DiagnosticEvent::Hash((request.catalog_id, request.hash));
    let DiagnosticEvent::Hash((path, hash)) = decode_event(&encode_event(&event).unwrap()).unwrap()
    else {
        panic!("wrong hash variant");
    };
    assert_eq!(path.to_string(), "catalog");
    assert_eq!(hash.as_slice(), &[9; 32]);
    for matches in [false, true] {
        let response = decode_catalog_response(
            &encode_catalog_response(&CatalogVerificationResponse {
                request_id: 456,
                matches,
            })
            .unwrap(),
        )
        .unwrap();
        assert_eq!(response.request_id, 456);
        assert_eq!(response.matches, matches);
    }
    let id = to_static_short_string("condition").unwrap();
    let DiagnosticEvent::EnablingConditionRegister(decoded) =
        decode_event(&encode_event(&DiagnosticEvent::EnablingConditionRegister(id)).unwrap())
            .unwrap()
    else {
        panic!("wrong registration variant");
    };
    assert_eq!(decoded, id);
    for status in [
        EnablingConditionStatus::Active,
        EnablingConditionStatus::Inactive,
    ] {
        let notification = EnablingConditionNotification { id, status };
        let decoded = decode_notification(&encode_notification(&notification).unwrap()).unwrap();
        assert_eq!(decoded, notification);
        let DiagnosticEvent::EnablingConditionStatusChange((decoded_id, decoded_status)) =
            decode_event(
                &encode_event(&DiagnosticEvent::EnablingConditionStatusChange((
                    id, status,
                )))
                .unwrap(),
            )
            .unwrap()
        else {
            panic!("wrong status variant");
        };
        assert_eq!(decoded_id, id);
        assert_eq!(decoded_status, status);
    }
}
