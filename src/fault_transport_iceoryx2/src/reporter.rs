// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

//! Default worker-owned reporter adapter.

use core::time::Duration;
use std::time::Instant;

use common::{
    enabling_condition::EnablingConditionNotification,
    reporter_protocol::CatalogVerificationRequest, sink_error::SinkError, types::DiagnosticEvent,
};
use iceoryx2::{
    port::{client::Client, publisher::Publisher, subscriber::Subscriber},
    prelude::*,
};

use crate::{
    codec,
    service_names::{
        DFM_CATALOG_SERVICE_NAME, DIAGNOSTIC_FAULT_MANAGER_EVENT_SERVICE_NAME,
        ENABLING_CONDITION_NOTIFICATION_SERVICE_NAME, ServiceType,
    },
    wire::{
        WireCatalogVerificationRequest, WireCatalogVerificationResponse, WireDiagnosticEvent,
        WireEnablingConditionNotification,
    },
};
use common::transport::ReporterTransport;

/// Native iceoryx2 adapter. Construct inside a transport factory, not on the
/// application thread. Service configuration must agree with the DFM adapter.
pub struct Iceoryx2ReporterTransport {
    publisher: Publisher<ServiceType, WireDiagnosticEvent, ()>,
    notifications: Option<Subscriber<ServiceType, WireEnablingConditionNotification, ()>>,
    catalogs: Client<
        ServiceType,
        WireCatalogVerificationRequest,
        (),
        WireCatalogVerificationResponse,
        (),
    >,
    node: Node<ServiceType>,
}

impl Iceoryx2ReporterTransport {
    /// Create the default native adapter.
    ///
    /// # Errors
    /// Returns `TransportDown` if a required resource cannot be created.
    pub fn try_new() -> Result<Self, SinkError> {
        Self::with_service_names(
            DIAGNOSTIC_FAULT_MANAGER_EVENT_SERVICE_NAME,
            DFM_CATALOG_SERVICE_NAME,
            ENABLING_CONDITION_NOTIFICATION_SERVICE_NAME,
        )
    }

    /// Override names for deployment namespaces or isolated protocol tests.
    /// Notifications retain the previous best-effort initialization behavior.
    ///
    /// # Errors
    /// Returns `InvalidServiceName` or `TransportDown` on setup failure.
    pub fn with_service_names(
        event: &str,
        catalog: &str,
        notification: &str,
    ) -> Result<Self, SinkError> {
        let node = NodeBuilder::new()
            .create::<ServiceType>()
            .map_err(|_| SinkError::TransportDown)?;
        let event_name = ServiceName::new(event).map_err(|_| SinkError::InvalidServiceName)?;
        let service = node
            .service_builder(&event_name)
            .publish_subscribe::<WireDiagnosticEvent>()
            .open_or_create()
            .map_err(|_| SinkError::TransportDown)?;
        let publisher = service
            .publisher_builder()
            .unable_to_deliver_strategy(UnableToDeliverStrategy::DiscardSample)
            .create()
            .map_err(|_| SinkError::TransportDown)?;
        let catalog_name = ServiceName::new(catalog).map_err(|_| SinkError::InvalidServiceName)?;
        let service = node
            .service_builder(&catalog_name)
            .request_response::<WireCatalogVerificationRequest, WireCatalogVerificationResponse>()
            .open_or_create()
            .map_err(|_| SinkError::TransportDown)?;
        let catalogs = service
            .client_builder()
            .unable_to_deliver_strategy(UnableToDeliverStrategy::DiscardSample)
            .create()
            .map_err(|_| SinkError::TransportDown)?;
        let notifications = ServiceName::new(notification)
            .ok()
            .and_then(|name| {
                node.service_builder(&name)
                    .publish_subscribe::<WireEnablingConditionNotification>()
                    .open_or_create()
                    .ok()
            })
            .and_then(|service| service.subscriber_builder().create().ok());
        Ok(Self {
            publisher,
            notifications,
            catalogs,
            node,
        })
    }
}

impl ReporterTransport for Iceoryx2ReporterTransport {
    fn publish_event(&mut self, event: &DiagnosticEvent) -> Result<(), SinkError> {
        let sample = self
            .publisher
            .loan_uninit()
            .map_err(|_| SinkError::TransportDown)?;
        sample
            .write_payload(codec::encode_event(event)?)
            .send()
            .map_err(|_| SinkError::TransportDown)?;
        Ok(())
    }

    fn verify_catalog(
        &mut self,
        request: CatalogVerificationRequest,
        timeout: Duration,
    ) -> Result<bool, SinkError> {
        let start = Instant::now();
        let request_id = request.request_id;
        let pending = self
            .catalogs
            .send_copy(codec::encode_catalog_request(&request)?)
            .map_err(|_| SinkError::TransportDown)?;
        while start.elapsed() < timeout {
            if let Some(response) = pending.receive().map_err(|_| SinkError::TransportDown)? {
                let response = codec::decode_catalog_response(response.payload())?;
                if response.request_id == request_id {
                    return Ok(response.matches);
                }
            }
            self.node
                .wait(Duration::from_millis(1))
                .map_err(|_| SinkError::TransportDown)?;
        }
        Err(SinkError::Timeout)
    }

    fn receive_notification(&mut self) -> Result<Option<EnablingConditionNotification>, SinkError> {
        let Some(subscriber) = &self.notifications else {
            return Ok(None);
        };
        subscriber
            .receive()
            .map_err(|_| SinkError::TransportDown)?
            .map(|sample| codec::decode_notification(sample.payload()).map_err(SinkError::from))
            .transpose()
    }
}

#[cfg(all(test, not(miri)))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use alloc::sync::Arc;
    use core::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;

    #[test]
    #[serial_test::serial(ipc)]
    fn v3_catalog_never_falls_back_to_old_namespace() {
        assert_eq!(DFM_CATALOG_SERVICE_NAME, "dfm/native/v3/catalog");
        let prefix = crate::unique_ipc_service_name("namespace_isolation");
        let old_catalog = format!("{prefix}/dfm/catalog/v2");
        let v3_catalog = format!("{prefix}/{DFM_CATALOG_SERVICE_NAME}");
        let (ready, started) = mpsc::sync_channel(1);
        let (stop, stopped) = mpsc::channel();
        let old_server = std::thread::spawn(move || {
            let node = NodeBuilder::new().create::<ServiceType>().unwrap();
            // Even a server speaking the new schema on the OLD name cannot
            // verify this reporter. Namespace isolation does not rely on layout.
            let service = node.service_builder(&ServiceName::new(&old_catalog).unwrap())
                .request_response::<WireCatalogVerificationRequest, WireCatalogVerificationResponse>()
                .open_or_create().unwrap();
            let server = service.server_builder().create().unwrap();
            ready.send(()).unwrap();
            let mut received = 0u32;
            while stopped.try_recv().is_err() {
                while let Some(request) = server.receive().unwrap() {
                    received = received.saturating_add(1);
                    request
                        .send_copy(WireCatalogVerificationResponse {
                            request_id: request.payload().request_id,
                            matches: true,
                        })
                        .unwrap();
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            received
        });
        started.recv_timeout(Duration::from_secs(2)).unwrap();
        let mut reporter = Iceoryx2ReporterTransport::with_service_names(
            &format!("{prefix}/{DIAGNOSTIC_FAULT_MANAGER_EVENT_SERVICE_NAME}"),
            &v3_catalog,
            &format!("{prefix}/{ENABLING_CONDITION_NOTIFICATION_SERVICE_NAME}"),
        )
        .unwrap();
        let result = reporter.verify_catalog(
            CatalogVerificationRequest {
                request_id: 1,
                catalog_id: common::types::to_static_long_string("known").unwrap(),
                hash: common::types::Sha256Vec::new(),
            },
            Duration::from_millis(50),
        );
        stop.send(()).unwrap();
        assert_eq!(old_server.join().unwrap(), 0);
        assert_eq!(result, Err(SinkError::Timeout));
    }

    #[test]
    #[serial_test::serial(ipc)]
    fn event_saturation_does_not_block_worker_sends() {
        let prefix = crate::unique_ipc_service_name("event_saturation");
        let event_name = format!("{prefix}/event");
        let subscriber_name = event_name.clone();
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let (resume_tx, resume_rx) = mpsc::channel::<()>();
        let subscriber = std::thread::spawn(move || {
            let node = NodeBuilder::new().create::<ServiceType>().unwrap();
            let name = ServiceName::new(&subscriber_name).unwrap();
            let service = node
                .service_builder(&name)
                .publish_subscribe::<WireDiagnosticEvent>()
                .enable_safe_overflow(false)
                .subscriber_max_buffer_size(1)
                .open_or_create()
                .unwrap();
            let subscriber = service
                .subscriber_builder()
                .buffer_size(1)
                .create()
                .unwrap();
            ready_tx.send(()).unwrap();
            let _ = resume_rx.recv_timeout(Duration::from_millis(800));
            // Drain until the sending test has released its endpoint.
            while resume_rx.try_recv() != Err(mpsc::TryRecvError::Disconnected) {
                while subscriber.receive().unwrap().is_some() {}
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        ready_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let mut endpoint = Iceoryx2ReporterTransport::with_service_names(
            &event_name,
            &format!("{prefix}/catalog"),
            &format!("{prefix}/notification"),
        )
        .unwrap();
        let event = DiagnosticEvent::EnablingConditionRegister(
            common::types::to_static_short_string("condition").unwrap(),
        );
        endpoint.publish_event(&event).unwrap();
        let start = Instant::now();
        endpoint.publish_event(&event).unwrap();
        let elapsed = start.elapsed();
        drop(endpoint);
        drop(resume_tx);
        subscriber.join().unwrap();
        assert!(
            elapsed < Duration::from_millis(500),
            "event send blocked: {elapsed:?}"
        );
    }

    #[test]
    #[serial_test::serial(ipc)]
    fn catalog_saturation_respects_timeout_and_recovers_after_server_resumes() {
        let prefix = crate::unique_ipc_service_name("catalog_saturation");
        let catalog = format!("{prefix}/catalog");
        let server_name = catalog.clone();
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let (resume_tx, resume_rx) = mpsc::channel();
        let (drained_tx, drained_rx) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let server_stop = Arc::clone(&stop);
        let server = std::thread::spawn(move || {
            let node = NodeBuilder::new().create::<ServiceType>().unwrap();
            let name = ServiceName::new(&server_name).unwrap();
            let service = node
                .service_builder(&name)
                .request_response::<WireCatalogVerificationRequest, WireCatalogVerificationResponse>()
                .enable_safe_overflow_for_requests(false)
                .max_active_requests_per_client(1)
                .open_or_create()
                .unwrap();
            let server = service.server_builder().create().unwrap();
            ready_tx.send(()).unwrap();
            // A watchdog drains even the broken blocking implementation, so RED
            // fails with an assertion rather than hanging the test executable.
            let _ = resume_rx.recv_timeout(Duration::from_millis(800));
            let mut resumed = false;
            while !server_stop.load(Ordering::Acquire) {
                while let Some(request) = server.receive().unwrap() {
                    let _ = request.send_copy(WireCatalogVerificationResponse {
                        request_id: request.payload().request_id,
                        matches: true,
                    });
                }
                if !resumed {
                    drained_tx.send(()).unwrap();
                    resumed = true;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        ready_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let mut endpoint = Iceoryx2ReporterTransport::with_service_names(
            &format!("{prefix}/event"),
            &catalog,
            &format!("{prefix}/notification"),
        )
        .unwrap();
        let request = |request_id| CatalogVerificationRequest {
            request_id,
            catalog_id: common::types::to_static_long_string("known").unwrap(),
            hash: common::types::Sha256Vec::default(),
        };
        assert_eq!(
            endpoint.verify_catalog(request(1), Duration::from_millis(50)),
            Err(SinkError::Timeout)
        );
        let start = Instant::now();
        let saturated = endpoint.verify_catalog(request(2), Duration::from_millis(50));
        let elapsed = start.elapsed();
        let _ = resume_tx.send(());
        drained_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let recovered = endpoint.verify_catalog(request(3), Duration::from_secs(2));
        drop(endpoint);
        stop.store(true, Ordering::Release);
        server.join().unwrap();
        assert_eq!(saturated, Err(SinkError::Timeout));
        assert!(
            elapsed < Duration::from_millis(500),
            "catalog send exceeded timeout: {elapsed:?}"
        );
        assert_eq!(recovered, Ok(true));
    }
}
