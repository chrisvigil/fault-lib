// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)
//! Native query I/O, independent of SOVD processing and storage.
use crate::{
    service_names::{DFM_QUERY_SERVICE_NAME, ServiceType},
    wire::query::{DfmQueryRequest, DfmQueryResponse},
};
use common::sink_error::SinkError;
use core::time::Duration;
use iceoryx2::{
    port::{client::Client, server::Server},
    prelude::*,
};

pub struct NativeQueryClient {
    client: Client<ServiceType, DfmQueryRequest, (), DfmQueryResponse, ()>,
    node: Node<ServiceType>,
}
impl NativeQueryClient {
    /// Create a native query client.
    ///
    /// # Errors
    /// Returns a native setup failure.
    pub fn new() -> Result<Self, SinkError> {
        let node = NodeBuilder::new()
            .create::<ServiceType>()
            .map_err(|_| SinkError::TransportDown)?;
        let name =
            ServiceName::new(DFM_QUERY_SERVICE_NAME).map_err(|_| SinkError::InvalidServiceName)?;
        let service = node
            .service_builder(&name)
            .request_response::<DfmQueryRequest, DfmQueryResponse>()
            .open_or_create()
            .map_err(|_| SinkError::TransportDown)?;
        let client = service
            .client_builder()
            .unable_to_deliver_strategy(UnableToDeliverStrategy::DiscardSample)
            .create()
            .map_err(|_| SinkError::TransportDown)?;
        Ok(Self { client, node })
    }
    /// Send and await one requester-routed response.
    ///
    /// # Errors
    /// Returns timeout or native transport failure.
    pub fn request(
        &self,
        request: DfmQueryRequest,
        timeout: Duration,
    ) -> Result<DfmQueryResponse, SinkError> {
        let start = std::time::Instant::now();
        let pending = self
            .client
            .send_copy(request)
            .map_err(|_| SinkError::TransportDown)?;
        while start.elapsed() < timeout {
            if let Some(response) = pending.receive().map_err(|_| SinkError::TransportDown)? {
                return Ok(response.payload().clone());
            }
            self.node
                .wait(Duration::from_millis(1))
                .map_err(|_| SinkError::TransportDown)?;
        }
        Err(SinkError::Timeout)
    }
}

pub struct NativeQueryServer {
    server: Server<ServiceType, DfmQueryRequest, (), DfmQueryResponse, ()>,
}
impl NativeQueryServer {
    /// Create the server on the calling/owning worker thread.
    ///
    /// # Errors
    /// Returns a native setup failure.
    pub fn new() -> Result<Self, SinkError> {
        let node = NodeBuilder::new()
            .create::<ServiceType>()
            .map_err(|_| SinkError::TransportDown)?;
        let name =
            ServiceName::new(DFM_QUERY_SERVICE_NAME).map_err(|_| SinkError::InvalidServiceName)?;
        let service = node
            .service_builder(&name)
            .request_response::<DfmQueryRequest, DfmQueryResponse>()
            .open_or_create()
            .map_err(|_| SinkError::TransportDown)?;
        let server = service
            .server_builder()
            .unable_to_deliver_strategy(UnableToDeliverStrategy::DiscardSample)
            .create()
            .map_err(|_| SinkError::TransportDown)?;
        Ok(Self { server })
    }
    /// Drain pending requests through a domain-owned handler.
    ///
    /// # Errors
    /// Returns a native receive/send failure.
    pub fn poll(
        &self,
        handle: &dyn Fn(&DfmQueryRequest) -> DfmQueryResponse,
    ) -> Result<(), SinkError> {
        while let Some(request) = self
            .server
            .receive()
            .map_err(|_| SinkError::TransportDown)?
        {
            request
                .send_copy(handle(request.payload()))
                .map_err(|_| SinkError::TransportDown)?;
        }
        Ok(())
    }
}
