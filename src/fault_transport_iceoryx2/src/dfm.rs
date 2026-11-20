// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)
//! Worker-owned native DFM endpoint. Processing and persistence stay in `dfm_lib`.
use crate::{
    codec,
    service_names::{
        DFM_CATALOG_SERVICE_NAME, DIAGNOSTIC_FAULT_MANAGER_EVENT_SERVICE_NAME,
        DIAGNOSTIC_FAULT_MANAGER_HASH_CHECK_RESPONSE_SERVICE_NAME,
        ENABLING_CONDITION_NOTIFICATION_SERVICE_NAME, ServiceType,
    },
    wire::{
        WireCatalogVerificationRequest, WireCatalogVerificationResponse, WireDiagnosticEvent,
        WireEnablingConditionNotification,
    },
};
use common::{
    enabling_condition::EnablingConditionNotification,
    reporter_protocol::{CatalogVerificationRequest, CatalogVerificationResponse},
    sink_error::SinkError,
    transport::{DfmProtocolTransport, DfmTransport},
    types::DiagnosticEvent,
};
use core::time::Duration;
use iceoryx2::{
    port::{publisher::Publisher, server::Server, subscriber::Subscriber},
    prelude::*,
};

/// Native endpoint initialization failure.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum TransportInitError {
    #[error("node creation failed: {0}")]
    NodeCreation(String),
    #[error("service creation failed: {0}")]
    ServiceCreation(String),
}

pub struct Iceoryx2Transport {
    hashes: Publisher<ServiceType, bool, ()>,
    notifications: Publisher<ServiceType, WireEnablingConditionNotification, ()>,
    events: Subscriber<ServiceType, WireDiagnosticEvent, ()>,
    catalogs: Server<
        ServiceType,
        WireCatalogVerificationRequest,
        (),
        WireCatalogVerificationResponse,
        (),
    >,
    node: Node<ServiceType>,
}

impl Default for Iceoryx2Transport {
    #[allow(clippy::expect_used)]
    fn default() -> Self {
        Self::try_new().expect("native DFM initialization failed")
    }
}
impl Iceoryx2Transport {
    /// Construct the default endpoint.
    ///
    /// # Panics
    /// Panics if native setup fails; prefer `try_new`.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    /// Construct the default versioned native endpoint.
    ///
    /// # Errors
    /// Returns a native resource initialization failure.
    pub fn try_new() -> Result<Self, TransportInitError> {
        Self::create(
            DIAGNOSTIC_FAULT_MANAGER_EVENT_SERVICE_NAME,
            DFM_CATALOG_SERVICE_NAME,
            ENABLING_CONDITION_NOTIFICATION_SERVICE_NAME,
            DIAGNOSTIC_FAULT_MANAGER_HASH_CHECK_RESPONSE_SERVICE_NAME,
        )
    }
    /// Override the deployment namespace on all paired channels.
    ///
    /// # Errors
    /// Returns an initialization error for invalid names/resources.
    pub fn with_service_names(
        event: &str,
        catalog: &str,
        notification: &str,
    ) -> Result<Self, TransportInitError> {
        Self::create(
            event,
            catalog,
            notification,
            &format!("{catalog}/legacy_hash"),
        )
    }
    fn create(
        event: &str,
        catalog: &str,
        notification: &str,
        hash: &str,
    ) -> Result<Self, TransportInitError> {
        let node = NodeBuilder::new()
            .create::<ServiceType>()
            .map_err(|e| TransportInitError::NodeCreation(e.to_string()))?;
        let name = |s: &str| {
            ServiceName::new(s).map_err(|e| TransportInitError::ServiceCreation(e.to_string()))
        };
        let failure = |e: String| TransportInitError::ServiceCreation(e);
        let service = node
            .service_builder(&name(event)?)
            .publish_subscribe::<WireDiagnosticEvent>()
            .open_or_create()
            .map_err(|e| failure(e.to_string()))?;
        let events = service
            .subscriber_builder()
            .create()
            .map_err(|e| failure(e.to_string()))?;
        let service = node
            .service_builder(&name(hash)?)
            .publish_subscribe::<bool>()
            .open_or_create()
            .map_err(|e| failure(e.to_string()))?;
        let hashes = service
            .publisher_builder()
            .unable_to_deliver_strategy(UnableToDeliverStrategy::DiscardSample)
            .create()
            .map_err(|e| failure(e.to_string()))?;
        let service = node
            .service_builder(&name(notification)?)
            .publish_subscribe::<WireEnablingConditionNotification>()
            .open_or_create()
            .map_err(|e| failure(e.to_string()))?;
        let notifications = service
            .publisher_builder()
            .unable_to_deliver_strategy(UnableToDeliverStrategy::DiscardSample)
            .create()
            .map_err(|e| failure(e.to_string()))?;
        let service = node
            .service_builder(&name(catalog)?)
            .request_response::<WireCatalogVerificationRequest, WireCatalogVerificationResponse>()
            .open_or_create()
            .map_err(|e| failure(e.to_string()))?;
        let catalogs = service
            .server_builder()
            .unable_to_deliver_strategy(UnableToDeliverStrategy::DiscardSample)
            .create()
            .map_err(|e| failure(e.to_string()))?;
        Ok(Self {
            hashes,
            notifications,
            events,
            catalogs,
            node,
        })
    }
}
impl DfmTransport for Iceoryx2Transport {
    fn receive_event(&self) -> Result<Option<DiagnosticEvent>, SinkError> {
        self.events
            .receive()
            .map_err(|_| SinkError::TransportDown)?
            .map(|sample| codec::decode_event(sample.payload()).map_err(SinkError::from))
            .transpose()
    }
    fn publish_hash_response(&self, response: bool) -> Result<(), SinkError> {
        self.hashes
            .loan_uninit()
            .map_err(|_| SinkError::TransportDown)?
            .write_payload(response)
            .send()
            .map(|_| ())
            .map_err(|_| SinkError::TransportDown)
    }
    fn publish_ec_notification(
        &self,
        notification: EnablingConditionNotification,
    ) -> Result<(), SinkError> {
        self.notifications
            .loan_uninit()
            .map_err(|_| SinkError::TransportDown)?
            .write_payload(codec::encode_notification(&notification)?)
            .send()
            .map(|_| ())
            .map_err(|_| SinkError::TransportDown)
    }
    fn wait(&self, timeout: Duration) -> Result<bool, SinkError> {
        Ok(self.node.wait(timeout).is_ok())
    }
}
impl DfmProtocolTransport for Iceoryx2Transport {
    fn poll_catalog_requests(
        &self,
        verify: &dyn Fn(&CatalogVerificationRequest) -> bool,
    ) -> Result<(), SinkError> {
        for _ in 0..64 {
            let Some(request) = self
                .catalogs
                .receive()
                .map_err(|_| SinkError::TransportDown)?
            else {
                break;
            };
            let logical = codec::decode_catalog_request(request.payload())?;
            let response = CatalogVerificationResponse {
                request_id: logical.request_id,
                matches: verify(&logical),
            };
            request
                .send_copy(codec::encode_catalog_response(&response)?)
                .map_err(|_| SinkError::TransportDown)?;
        }
        Ok(())
    }
}

#[cfg(all(test, not(miri)))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    #[serial_test::serial(ipc)]
    fn saturated_condition_subscriber_does_not_block_dfm() {
        let prefix = crate::unique_ipc_service_name("saturated_condition");
        let name = format!("{prefix}/notification");
        let node = NodeBuilder::new().create::<ServiceType>().unwrap();
        let service = node
            .service_builder(&ServiceName::new(&name).unwrap())
            .publish_subscribe::<WireEnablingConditionNotification>()
            .enable_safe_overflow(false)
            .subscriber_max_buffer_size(1)
            .open_or_create()
            .unwrap();
        let subscriber = service
            .subscriber_builder()
            .buffer_size(1)
            .create()
            .unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let transport = Iceoryx2Transport::with_service_names(
                &format!("{prefix}/event"),
                &format!("{prefix}/catalog"),
                &name,
            )
            .unwrap();
            let notification = EnablingConditionNotification {
                id: common::types::to_static_short_string("condition").unwrap(),
                status: common::EnablingConditionStatus::Active,
            };
            transport
                .publish_ec_notification(notification.clone())
                .unwrap();
            transport.publish_ec_notification(notification).unwrap();
            tx.send(()).unwrap();
        });
        let completed = rx.recv_timeout(Duration::from_millis(300));
        while subscriber.receive().unwrap().is_some() {}
        worker.join().unwrap();
        assert!(
            completed.is_ok(),
            "condition broadcasting blocked on a full subscriber"
        );
    }
}
