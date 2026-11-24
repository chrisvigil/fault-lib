/*
 * SPDX-License-Identifier: Apache-2.0
 * SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)
 *
 * See the NOTICE file(s) distributed with this work for additional
 * information regarding copyright ownership.
 *
 * This program and the accompanying materials are made available under the
 * terms of the Apache License Version 2.0 which is available at
 * https://www.apache.org/licenses/LICENSE-2.0
 */

//! DFM-side query request handler.
//!
//! [`DfmQueryServer`] receives [`DfmQueryRequest`]s from external diagnostic
//! tools via iceoryx2 request-response and dispatches them to the local
//! [`SovdFaultManager`]. Called from the DFM event loop via [`poll`](DfmQueryServer::poll).

use common::sink_error::SinkError;
use fault_transport_iceoryx2::wire::{WireVector, query::WireFaultVec};
use fault_transport_iceoryx2::{
    query::NativeQueryServer,
    wire::{
        WireShortString as ShortString,
        query::{
            DfmQueryError, DfmQueryRequest, DfmQueryResponse, IpcFaultListResponse,
            MAX_FAULTS_PER_RESPONSE,
        },
    },
};

use crate::{
    query_conversion::{env_data_to_ipc, sovd_fault_to_ipc},
    sovd_fault_manager::{Error as SovdError, SovdFaultManager},
    sovd_fault_storage::SovdFaultStateStorage,
};

/// Server-side handler for DFM query requests.
///
/// Wraps an iceoryx2 `Server` and a reference to the `SovdFaultManager`.
/// Call [`poll`](Self::poll) from the DFM event loop to process pending
/// requests.
pub struct DfmQueryServer<S: SovdFaultStateStorage> {
    server: NativeQueryServer,
    sovd_manager: SovdFaultManager<S>,
}

impl<S: SovdFaultStateStorage + 'static> crate::query_service::DfmQueryService
    for DfmQueryServer<S>
{
    fn poll(&self) -> Result<(), SinkError> {
        Self::poll(self)
    }
}

impl<S: SovdFaultStateStorage> DfmQueryServer<S> {
    /// Create a new native query server on its owning worker thread.
    ///
    /// Opens the versioned native query service through the adapter.
    ///
    /// # Errors
    ///
    /// Returns `SinkError::TransportDown` if the iceoryx2 service or server
    /// port cannot be created.
    pub fn new(sovd_manager: SovdFaultManager<S>) -> Result<Self, SinkError> {
        let server = NativeQueryServer::new()?;

        Ok(Self {
            server,
            sovd_manager,
        })
    }

    /// Process all pending query requests (non-blocking).
    ///
    /// Called once per DFM event-loop iteration. Drains all queued requests,
    /// dispatches each to [`SovdFaultManager`], and sends the response back
    /// to the requesting client.
    ///
    /// Errors from individual requests are sent as `DfmQueryResponse::Error`
    /// to the client - they do not propagate to the caller. Only transport-level
    /// failures (send/receive broken) return `Err`.
    pub fn poll(&self) -> Result<(), SinkError> {
        self.server.poll(&|request| self.handle_request(request))
    }

    fn handle_request(&self, request: &DfmQueryRequest) -> DfmQueryResponse {
        self.try_handle_request(request)
            .unwrap_or_else(DfmQueryResponse::Error)
    }

    fn try_handle_request(
        &self,
        request: &DfmQueryRequest,
    ) -> Result<DfmQueryResponse, DfmQueryError> {
        // Wire strings are bytes, not guaranteed UTF-8. Never replace malformed
        // identifier bytes: doing so could select a different fault for deletion.
        Ok(match request {
            DfmQueryRequest::GetAllFaults(path) => {
                let path_str = core::str::from_utf8(path.as_bytes())
                    .map_err(|_| DfmQueryError::BadArgument)?;
                match self.sovd_manager.get_all_faults(path_str) {
                    Ok(faults) => {
                        let total_count = u32::try_from(faults.len()).unwrap_or(u32::MAX);
                        let mut ipc_faults = IpcFaultListResponse {
                            faults: WireFaultVec::new(),
                            total_count,
                        };
                        for fault in faults.iter().take(MAX_FAULTS_PER_RESPONSE) {
                            let _ = ipc_faults.faults.push(sovd_fault_to_ipc(fault));
                        }
                        DfmQueryResponse::FaultList(ipc_faults)
                    }
                    Err(e) => DfmQueryResponse::Error(sovd_error_to_ipc(e)),
                }
            }
            DfmQueryRequest::GetFault(path, fault_code) => {
                let path_str = core::str::from_utf8(path.as_bytes())
                    .map_err(|_| DfmQueryError::BadArgument)?;
                let code_str = core::str::from_utf8(fault_code.as_bytes())
                    .map_err(|_| DfmQueryError::BadArgument)?;
                match self.sovd_manager.get_fault(path_str, code_str) {
                    Ok((fault, env)) => DfmQueryResponse::SingleFault(
                        sovd_fault_to_ipc(&fault),
                        env_data_to_ipc(&env),
                    ),
                    Err(e) => DfmQueryResponse::Error(sovd_error_to_ipc(e)),
                }
            }
            DfmQueryRequest::DeleteAllFaults(path) => {
                let path_str = core::str::from_utf8(path.as_bytes())
                    .map_err(|_| DfmQueryError::BadArgument)?;
                match self.sovd_manager.delete_all_faults(path_str) {
                    Ok(()) => DfmQueryResponse::Ok,
                    Err(e) => DfmQueryResponse::Error(sovd_error_to_ipc(e)),
                }
            }
            DfmQueryRequest::DeleteFault(path, fault_code) => {
                let path_str = core::str::from_utf8(path.as_bytes())
                    .map_err(|_| DfmQueryError::BadArgument)?;
                let code_str = core::str::from_utf8(fault_code.as_bytes())
                    .map_err(|_| DfmQueryError::BadArgument)?;
                match self.sovd_manager.delete_fault(path_str, code_str) {
                    Ok(()) => DfmQueryResponse::Ok,
                    Err(e) => DfmQueryResponse::Error(sovd_error_to_ipc(e)),
                }
            }
        })
    }
}

fn sovd_error_to_ipc(e: SovdError) -> DfmQueryError {
    match e {
        SovdError::BadArgument => DfmQueryError::BadArgument,
        SovdError::NotFound => DfmQueryError::NotFound,
        SovdError::Storage(msg) => {
            let truncated = ShortString::from_str_truncated(&msg).unwrap_or_default();
            if msg.len() > truncated.len() {
                tracing::warn!(
                    "IPC error message truncation: input {} bytes -> {} bytes",
                    msg.len(),
                    truncated.len()
                );
            }
            DfmQueryError::StorageError(truncated)
        }
    }
}
