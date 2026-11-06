// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

//! Default worker-owned reporter adapter.

use core::time::Duration;
use std::time::Instant;

use common::{
    enabling_condition::EnablingConditionNotification,
    ipc_service_name::{
        DFM_CATALOG_SERVICE_NAME, DIAGNOSTIC_FAULT_MANAGER_EVENT_SERVICE_NAME,
        ENABLING_CONDITION_NOTIFICATION_SERVICE_NAME,
    },
    ipc_service_type::ServiceType,
    reporter_protocol::{CatalogVerificationRequest, CatalogVerificationResponse},
    sink_error::SinkError,
    types::DiagnosticEvent,
};
use iceoryx2::{
    port::{client::Client, publisher::Publisher, subscriber::Subscriber},
    prelude::*,
};

use crate::transport::ReporterTransport;

/// Native iceoryx2 adapter. Construct inside a transport factory, not on the
/// application thread. Service configuration must agree with the DFM adapter.
pub struct Iceoryx2ReporterTransport {
    publisher: Publisher<ServiceType, DiagnosticEvent, ()>,
    notifications: Option<Subscriber<ServiceType, EnablingConditionNotification, ()>>,
    catalogs: Client<ServiceType, CatalogVerificationRequest, (), CatalogVerificationResponse, ()>,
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
            .publish_subscribe::<DiagnosticEvent>()
            .open_or_create()
            .map_err(|_| SinkError::TransportDown)?;
        let publisher = service
            .publisher_builder()
            .create()
            .map_err(|_| SinkError::TransportDown)?;
        let catalog_name = ServiceName::new(catalog).map_err(|_| SinkError::InvalidServiceName)?;
        let service = node
            .service_builder(&catalog_name)
            .request_response::<CatalogVerificationRequest, CatalogVerificationResponse>()
            .open_or_create()
            .map_err(|_| SinkError::TransportDown)?;
        let catalogs = service
            .client_builder()
            .create()
            .map_err(|_| SinkError::TransportDown)?;
        let notifications = ServiceName::new(notification)
            .ok()
            .and_then(|name| {
                node.service_builder(&name)
                    .publish_subscribe::<EnablingConditionNotification>()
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
            .write_payload(event.clone())
            .send()
            .map_err(|_| SinkError::TransportDown)?;
        Ok(())
    }

    fn verify_catalog(
        &mut self,
        request: CatalogVerificationRequest,
        timeout: Duration,
    ) -> Result<bool, SinkError> {
        let request_id = request.request_id;
        let pending = self
            .catalogs
            .send_copy(request)
            .map_err(|_| SinkError::TransportDown)?;
        let start = Instant::now();
        while start.elapsed() < timeout {
            if let Some(response) = pending.receive().map_err(|_| SinkError::TransportDown)? {
                let response = response.payload();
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
            .map(|sample| sample.map(|sample| sample.payload().clone()))
            .map_err(|_| SinkError::TransportDown)
    }
}
