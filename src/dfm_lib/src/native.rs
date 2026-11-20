// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

//! Optional native reporting convenience constructors.
use crate::{
    diagnostic_fault_manager::DiagnosticFaultManager, fault_catalog_registry::FaultCatalogRegistry,
    operation_cycle::OperationCycleProvider, sovd_fault_storage::SovdFaultStateStorage,
};
use fault_transport_iceoryx2::Iceoryx2Transport;

impl<S: SovdFaultStateStorage + 'static> DiagnosticFaultManager<S, Iceoryx2Transport> {
    /// Construct a native reporting manager.
    ///
    /// # Panics
    /// Panics on worker/native setup failure.
    pub fn new(storage: S, registry: FaultCatalogRegistry) -> Self {
        Self::with_cycle_provider(storage, registry, None)
    }

    /// Construct a native manager with an optional operation-cycle provider.
    ///
    /// # Panics
    /// Panics on worker/native setup failure.
    #[allow(clippy::expect_used)]
    pub fn with_cycle_provider(
        storage: S,
        registry: FaultCatalogRegistry,
        provider: Option<Box<dyn OperationCycleProvider>>,
    ) -> Self {
        Self::try_with_protocol_transport(storage, registry, provider, None, || {
            Iceoryx2Transport::try_new()
                .map_err(|e| common::sink_error::SinkError::Other(e.to_string().into()))
        })
        .expect("DFM initialization failed")
    }

    /// Construct a native reporting manager with native query I/O.
    ///
    /// # Panics
    /// Panics on worker/reporting setup failure. Query setup failure is non-fatal.
    #[allow(clippy::expect_used)]
    #[cfg(feature = "iceoryx2-query")]
    pub fn with_query_server(storage: S, registry: FaultCatalogRegistry) -> Self {
        Self::try_with_protocol_transport(
            storage,
            registry,
            None,
            Some(crate::query_service::native_query_service_factory()),
            || {
                Iceoryx2Transport::try_new()
                    .map_err(|e| common::sink_error::SinkError::Other(e.to_string().into()))
            },
        )
        .expect("DFM initialization failed")
    }
}
