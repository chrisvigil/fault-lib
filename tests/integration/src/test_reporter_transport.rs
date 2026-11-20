// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

use core::time::Duration;
use std::sync::{Arc, mpsc};

use common::{
    catalog::FaultCatalogBuilder,
    enabling_condition::{EnablingConditionNotification, EnablingConditionStatus},
    reporter_protocol::CatalogVerificationRequest,
    sink_error::SinkError,
    types::{DiagnosticEvent, Sha256Vec, to_static_long_string},
};
use dfm_lib::{
    DfmProtocolTransport, DfmTransport, Iceoryx2Transport,
    diagnostic_fault_manager::DiagnosticFaultManager, fault_catalog_registry::FaultCatalogRegistry,
    query_api::DfmQueryApi, sovd_fault_storage::KvsSovdFaultStateStorage,
};
use fault_lib::{
    FaultApi, ReporterTransport,
    iceoryx2_transport::Iceoryx2ReporterTransport,
    reporter::{Reporter, ReporterApi, ReporterConfig},
};
use serial_test::serial;

use crate::helpers::{hvac_catalog_config, shared_storage_path};

#[test]
#[serial(ipc)]
fn native_catalog_verdicts_are_routed_and_old_replies_cannot_satisfy_new_requests() {
    let prefix = format!("test/paired/{}", std::process::id());
    let event = format!("{prefix}/event");
    let catalog_service = format!("{prefix}/catalog");
    let notification = format!("{prefix}/notification");
    let (ready, started) = mpsc::sync_channel(1);
    let (stop, stopped) = mpsc::channel();
    let names = (event.clone(), catalog_service.clone(), notification.clone());
    let server = std::thread::spawn(move || {
        let transport =
            Iceoryx2Transport::with_service_names(&names.0, &names.1, &names.2).unwrap();
        ready.send(()).unwrap();
        while stopped.try_recv().is_err() {
            transport
                .poll_catalog_requests(&|request| {
                    if request.request_id == 2 {
                        std::thread::sleep(Duration::from_millis(40));
                    }
                    request.catalog_id.as_str() == "known"
                })
                .unwrap();
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    started.recv_timeout(Duration::from_secs(2)).unwrap();
    let barrier = Arc::new(std::sync::Barrier::new(2));
    let mut clients = Vec::new();
    for (id, expected) in [("known", true), ("unknown", false)] {
        let names = (event.clone(), catalog_service.clone(), notification.clone());
        let barrier = Arc::clone(&barrier);
        clients.push(std::thread::spawn(move || {
            let mut endpoint =
                Iceoryx2ReporterTransport::with_service_names(&names.0, &names.1, &names.2)
                    .unwrap();
            barrier.wait();
            // Same attempt ID across clients must not cross-route verdicts.
            let request = CatalogVerificationRequest {
                request_id: 1,
                catalog_id: to_static_long_string(id).unwrap(),
                hash: Sha256Vec::default(),
            };
            assert_eq!(
                endpoint
                    .verify_catalog(request, Duration::from_secs(1))
                    .unwrap(),
                expected
            );
        }));
    }
    for client in clients {
        client.join().unwrap();
    }
    let mut endpoint =
        Iceoryx2ReporterTransport::with_service_names(&event, &catalog_service, &notification)
            .unwrap();
    let request = CatalogVerificationRequest {
        request_id: 2,
        catalog_id: to_static_long_string("known").unwrap(),
        hash: Sha256Vec::default(),
    };
    assert_eq!(
        endpoint.verify_catalog(request, Duration::from_millis(10)),
        Err(SinkError::Timeout)
    );
    // The delayed positive reply to request 2 must not satisfy request 3.
    let request = CatalogVerificationRequest {
        request_id: 3,
        catalog_id: to_static_long_string("unknown").unwrap(),
        hash: Sha256Vec::default(),
    };
    assert!(
        !endpoint
            .verify_catalog(request, Duration::from_secs(1))
            .unwrap()
    );
    stop.send(()).unwrap();
    server.join().unwrap();
}

struct MemoryReporter {
    events: mpsc::Sender<DiagnosticEvent>,
    catalogs: mpsc::Sender<(CatalogVerificationRequest, mpsc::SyncSender<bool>)>,
    notifications: mpsc::Receiver<EnablingConditionNotification>,
}

impl ReporterTransport for MemoryReporter {
    fn publish_event(&mut self, event: &DiagnosticEvent) -> Result<(), SinkError> {
        self.events
            .send(event.clone())
            .map_err(|_| SinkError::TransportDown)
    }
    fn verify_catalog(
        &mut self,
        request: CatalogVerificationRequest,
        timeout: Duration,
    ) -> Result<bool, SinkError> {
        let (tx, rx) = mpsc::sync_channel(1);
        self.catalogs
            .send((request, tx))
            .map_err(|_| SinkError::TransportDown)?;
        rx.recv_timeout(timeout).map_err(|_| SinkError::Timeout)
    }
    fn receive_notification(&mut self) -> Result<Option<EnablingConditionNotification>, SinkError> {
        Ok(self.notifications.try_recv().ok())
    }
}

struct MemoryDfm {
    events: std::sync::Mutex<mpsc::Receiver<DiagnosticEvent>>,
    catalogs:
        std::sync::Mutex<mpsc::Receiver<(CatalogVerificationRequest, mpsc::SyncSender<bool>)>>,
    notifications: mpsc::Sender<EnablingConditionNotification>,
}

impl DfmTransport for MemoryDfm {
    fn receive_event(&self) -> Result<Option<DiagnosticEvent>, SinkError> {
        Ok(self.events.lock().unwrap().try_recv().ok())
    }
    fn publish_hash_response(&self, _: bool) -> Result<(), SinkError> {
        panic!("paired protocol must not use uncorrelated hash replies")
    }
    fn publish_ec_notification(
        &self,
        notification: EnablingConditionNotification,
    ) -> Result<(), SinkError> {
        self.notifications
            .send(notification)
            .map_err(|_| SinkError::TransportDown)
    }
    fn wait(&self, timeout: Duration) -> Result<bool, SinkError> {
        std::thread::sleep(timeout);
        Ok(true)
    }
}

impl DfmProtocolTransport for MemoryDfm {
    fn poll_catalog_requests(
        &self,
        verify: &dyn Fn(&CatalogVerificationRequest) -> bool,
    ) -> Result<(), SinkError> {
        while let Ok((request, reply)) = self.catalogs.lock().unwrap().try_recv() {
            let _ = reply.send(verify(&request));
        }
        Ok(())
    }
}

#[test]
#[serial]
fn paired_memory_endpoints_drive_real_reporter_dfm_and_condition_callbacks() {
    let config = hvac_catalog_config();
    let fault_id = config.faults.get(1).unwrap().id.clone(); // no reporter debounce
    let catalog = FaultCatalogBuilder::new()
        .cfg_struct(config.clone())
        .unwrap()
        .build();
    let registry = FaultCatalogRegistry::new(vec![
        FaultCatalogBuilder::new()
            .cfg_struct(config)
            .unwrap()
            .build(),
    ]);
    let (event_tx, event_rx) = mpsc::channel();
    let (catalog_tx, catalog_rx) = mpsc::channel();
    let (notification_tx, notification_rx) = mpsc::channel();
    let remote_notifications = notification_tx.clone();
    let storage = KvsSovdFaultStateStorage::new(shared_storage_path(), 0).unwrap();
    let dfm = DiagnosticFaultManager::try_with_protocol_transport(
        storage,
        registry,
        None,
        false,
        move || {
            Ok(MemoryDfm {
                events: std::sync::Mutex::new(event_rx),
                catalogs: std::sync::Mutex::new(catalog_rx),
                notifications: notification_tx,
            })
        },
    )
    .unwrap();
    let query = dfm.query_api();
    // Same cleanup convention as TestHarness::clean_catalogs: absent keys are fine.
    let _ = query.delete_all_faults("hvac");
    let api = FaultApi::try_new_with_transport(catalog, move || {
        Ok(MemoryReporter {
            events: event_tx,
            catalogs: catalog_tx,
            notifications: notification_rx,
        })
    })
    .unwrap();
    let mut reporter = Reporter::new(
        &fault_id,
        ReporterConfig {
            source: crate::helpers::make_fault_record(
                fault_id.clone(),
                common::fault::LifecycleStage::Failed,
            )
            .source,
            lifecycle_phase: common::fault::LifecyclePhase::Running,
            default_env_data: common::types::MetadataVec::new(),
        },
    )
    .unwrap();
    let record = reporter.create_record(common::fault::LifecycleStage::Failed);
    assert!(reporter.publish("hvac", record).is_ok());
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    loop {
        let (fault, _) = query
            .get_fault("hvac", "hvac.blower.speed_sensor_mismatch")
            .unwrap();
        if fault.typed_status.unwrap().test_failed == Some(true) {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "report never reached DFM storage"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let (callback_tx, callback_rx) = mpsc::channel();
    let monitor = FaultApi::create_fault_monitor(&["remote.condition"], move |_: &str, status| {
        callback_tx.send(status).unwrap();
    })
    .unwrap();
    // A remote provider notification traverses the real reporter worker.
    remote_notifications
        .send(EnablingConditionNotification {
            id: common::types::to_static_short_string("remote.condition").unwrap(),
            status: EnablingConditionStatus::Active,
        })
        .unwrap();
    assert_eq!(
        callback_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        EnablingConditionStatus::Active
    );
    drop(reporter);
    drop(monitor);
    drop(api);
    drop(dfm);
}
