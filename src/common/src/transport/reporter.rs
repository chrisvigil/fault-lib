// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

//! Platform integration below the library-owned queue and retry worker.

use core::time::Duration;

use crate::{
    enabling_condition::EnablingConditionNotification,
    reporter_protocol::CatalogVerificationRequest, sink_error::SinkError, types::DiagnosticEvent,
};

/// Worker-owned reporter endpoint matching `dfm_lib::DfmProtocolTransport`.
///
/// Construct this on the worker using `fault_lib::FaultApi::try_new_with_transport`.
/// Calls are serialized on that worker. Event sends and notification receives
/// must be non-blocking; catalog verification may block for at most `timeout`.
/// No method confirms fault processing or persistence. The library owns fault
/// retry/backpressure; enabling-condition operations remain best-effort.
///
/// Query/clear is deliberately outside this interface. No iceoryx2 resource
/// types or `ZeroCopySend` bounds are required here, although current message
/// payloads still use the existing bounded `common` types.
pub trait ReporterTransport: Send + 'static {
    /// Attempt one send. Only fault events are retried by the library.
    /// `DiagnosticEvent::Hash` is legacy-only; verification uses `verify_catalog`.
    ///
    /// # Errors
    /// Returns a transport/backpressure error if the send fails.
    fn publish_event(&mut self, event: &DiagnosticEvent) -> Result<(), SinkError>;

    /// Verify one catalog, accepting only its correlated, requester-routed reply.
    /// A mismatch is `Ok(false)`, not a timeout. Never fall back to a broadcast
    /// boolean. Expired replies must not satisfy later requests.
    ///
    /// # Errors
    /// Returns `SinkError::Timeout` on expiry, or a transport failure.
    fn verify_catalog(
        &mut self,
        request: CatalogVerificationRequest,
        timeout: Duration,
    ) -> Result<bool, SinkError>;

    /// Receive one condition notification without blocking. No snapshot/replay
    /// or automatic resynchronization is implied.
    ///
    /// # Errors
    /// Returns a transport error when notification reception fails.
    fn receive_notification(&mut self) -> Result<Option<EnablingConditionNotification>, SinkError>;
}
