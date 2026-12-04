// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

#![allow(clippy::unwrap_used)]

use core::time::Duration;
use std::{sync::mpsc, thread, time::Instant};

use common::{
    EnablingConditionNotification, EnablingConditionStatus, SourceId,
    catalog::FaultCatalogBuilder,
    fault::{FaultId, LifecyclePhase, LifecycleStage},
    types::{MetadataVec, to_static_short_string},
};
use dfm_lib::{
    DfmQueryApi, DfmTransport, Iceoryx2DfmQuery, Iceoryx2Transport,
    diagnostic_fault_manager::DiagnosticFaultManager, fault_catalog_registry::FaultCatalogRegistry,
    sovd_fault_storage::KvsSovdFaultStateStorage,
};
use fault_lib::{
    FaultApi,
    reporter::{Reporter, ReporterApi, ReporterConfig},
};

const CATALOG: &str = r#"{
    "id": "native_test",
    "version": 1,
    "faults": [{
        "id": {"Numeric": 42},
        "name": "Sensor",
        "category": "Hardware",
        "severity": "Error",
        "compliance": []
    }]
}"#;
const TIMEOUT: Duration = Duration::from_secs(3);

#[test]
fn default_reporter_interoperates_with_native_dfm_reporting_and_queries() {
    let catalog = || {
        FaultCatalogBuilder::new()
            .json_string(CATALOG)
            .unwrap()
            .build()
    };
    let dir = tempfile::tempdir().unwrap();
    let (ready, ready_rx) = mpsc::channel();
    let _dfm = DiagnosticFaultManager::with_transport(
        KvsSovdFaultStateStorage::new(dir.path(), 0).unwrap(),
        FaultCatalogRegistry::new(vec![catalog()]),
        None,
        true,
        move || {
            let transport = Iceoryx2Transport::try_new().unwrap();
            ready.send(()).unwrap();
            transport
        },
    );
    ready_rx.recv_timeout(TIMEOUT).unwrap();
    let _api = FaultApi::try_new(catalog()).unwrap();

    let mut reporter = Reporter::new(
        &FaultId::Numeric(42),
        ReporterConfig {
            source: SourceId {
                entity: to_static_short_string("native_test").unwrap(),
                ecu: None,
                domain: None,
                sw_component: None,
                instance: None,
            },
            lifecycle_phase: LifecyclePhase::Running,
            default_env_data: MetadataVec::new(),
        },
    )
    .unwrap();
    let record = reporter.create_record(LifecycleStage::Failed);
    reporter.publish("native_test", record).unwrap();

    let deadline = Instant::now() + TIMEOUT;
    loop {
        if let Ok(query) = Iceoryx2DfmQuery::new()
            && let Ok((fault, _)) = query.get_fault("native_test", "0x2A")
            && fault.occurrence_counter == Some(1)
        {
            assert_eq!(fault.typed_status.unwrap().test_failed, Some(true));
            break;
        }
        assert!(
            Instant::now() < deadline,
            "reported fault never reached the native query server"
        );
        thread::park_timeout(Duration::from_millis(10));
    }

    let (observed, updates) = mpsc::channel();
    let _monitor = FaultApi::create_fault_monitor(&["remote.ready"], move |_: &str, status| {
        observed.send(status).unwrap();
    })
    .unwrap();
    let remote = Iceoryx2Transport::try_new().unwrap();
    remote
        .publish_ec_notification(EnablingConditionNotification {
            id: to_static_short_string("remote.ready").unwrap(),
            status: EnablingConditionStatus::Active,
        })
        .unwrap();
    assert_eq!(
        updates.recv_timeout(TIMEOUT).unwrap(),
        EnablingConditionStatus::Active
    );
}
