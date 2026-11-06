// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

//! Separate executable: successful `FaultApi` initialization is process-global.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use common::{
    catalog::{FaultCatalog, FaultCatalogBuilder, FaultCatalogConfig},
    enabling_condition::EnablingConditionStatus,
    fault::{FaultDescriptor, FaultId, FaultSeverity, FaultType, LifecyclePhase, LifecycleStage},
    types::{DiagnosticEvent, to_static_short_string},
};
use core::time::Duration;
use dfm_lib::{
    diagnostic_fault_manager::DiagnosticFaultManager, fault_catalog_registry::FaultCatalogRegistry,
    query_api::DfmQueryApi, sovd_fault_storage::KvsSovdFaultStateStorage,
};
use fault_lib::{
    FaultApi, ReporterTransport,
    iceoryx2_transport::Iceoryx2ReporterTransport,
    reporter::{Reporter, ReporterApi, ReporterConfig},
};

fn catalog(version: u64) -> FaultCatalog {
    FaultCatalogBuilder::new()
        .cfg_struct(FaultCatalogConfig {
            id: "native_transport_test".into(),
            version,
            faults: vec![FaultDescriptor {
                id: FaultId::Numeric(42),
                name: to_static_short_string("test").unwrap(),
                summary: None,
                category: FaultType::Communication,
                severity: FaultSeverity::Error,
                compliance: common::fault::ComplianceVec::new(),
                reporter_side_debounce: None,
                reporter_side_reset: None,
                manager_side_debounce: None,
                manager_side_reset: None,
            }],
        })
        .unwrap()
        .build()
}

#[test]
#[serial_test::serial(ipc)]
fn native_default_reporter_verifies_catalog_persists_fault_and_receives_condition_changes() {
    let dir = tempfile::tempdir().unwrap();
    let storage = KvsSovdFaultStateStorage::new(dir.path(), 0).unwrap();
    let dfm = DiagnosticFaultManager::new(storage, FaultCatalogRegistry::new(vec![catalog(1)]));
    assert!(FaultApi::try_new(catalog(2)).is_err());
    assert!(FaultApi::try_get_fault_catalog().is_none());
    let api = FaultApi::try_new(catalog(1)).unwrap();
    let mut reporter = Reporter::new(
        &FaultId::Numeric(42),
        ReporterConfig {
            source: common::SourceId {
                entity: to_static_short_string("native").unwrap(),
                ecu: None,
                domain: None,
                sw_component: None,
                instance: None,
            },
            lifecycle_phase: LifecyclePhase::Running,
            default_env_data: common::types::MetadataVec::new(),
        },
    )
    .unwrap();
    let record = reporter.create_record(LifecycleStage::Failed);
    reporter.publish("native_transport_test", record).unwrap();
    let query = dfm.query_api();
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    loop {
        let (fault, _) = query.get_fault("native_transport_test", "0x002A").unwrap();
        if fault.typed_status.unwrap().test_failed == Some(true) {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "native report did not reach storage"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let monitor = FaultApi::create_fault_monitor(&["native.condition"], move |_: &str, status| {
        tx.send(status).unwrap();
    })
    .unwrap();
    let mut remote = Iceoryx2ReporterTransport::try_new().unwrap();
    let id = to_static_short_string("native.condition").unwrap();
    remote
        .publish_event(&DiagnosticEvent::EnablingConditionRegister(id))
        .unwrap();
    remote
        .publish_event(&DiagnosticEvent::EnablingConditionStatusChange((
            id,
            EnablingConditionStatus::Active,
        )))
        .unwrap();
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        EnablingConditionStatus::Active
    );
    remote
        .publish_event(&DiagnosticEvent::EnablingConditionStatusChange((
            id,
            EnablingConditionStatus::Active,
        )))
        .unwrap();
    assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
    // A newly registered monitor does not trigger implicit state synchronization.
    let (late_tx, late_rx) = std::sync::mpsc::channel();
    let late_monitor =
        FaultApi::create_fault_monitor(&["native.condition"], move |_: &str, status| {
            late_tx.send(status).unwrap();
        })
        .unwrap();
    assert!(late_rx.recv_timeout(Duration::from_millis(100)).is_err());
    drop((monitor, late_monitor, reporter, api));
    drop(dfm);
}
