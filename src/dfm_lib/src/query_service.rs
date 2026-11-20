// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

//! Worker-owned query services independent of the reporting transport.
use crate::sovd_fault_manager::SovdFaultManager;
#[cfg(feature = "iceoryx2-query")]
use crate::sovd_fault_storage::SovdFaultStateStorage;
use common::sink_error::SinkError;

/// Created, polled and dropped on the DFM worker. Implementations need not be Send.
pub trait DfmQueryService: 'static {
    /// Process pending external query/clear operations without blocking the loop.
    ///
    /// # Errors
    /// Errors are logged by the loop and do not disable reporting.
    fn poll(&self) -> Result<(), SinkError>;
}

/// Runs after transport initialization with the same shared storage and registry.
pub type QueryServiceFactory<S> =
    Box<dyn FnOnce(SovdFaultManager<S>) -> Result<Box<dyn DfmQueryService>, SinkError> + Send>;

/// Select native query I/O independently of reporting.
#[must_use]
#[cfg(feature = "iceoryx2-query")]
pub fn native_query_service_factory<S: SovdFaultStateStorage + 'static>() -> QueryServiceFactory<S>
{
    Box::new(|manager| Ok(Box::new(crate::query_server::DfmQueryServer::new(manager)?)))
}
