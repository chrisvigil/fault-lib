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

//! Top-level Diagnostic Fault Manager (DFM) orchestrator.
//!
//! [`DiagnosticFaultManager`] wires together the IPC transport,
//! fault-record processor, catalog/enabling-condition registries,
//! operation-cycle tracker, and SOVD fault manager into a single
//! run-loop that processes incoming diagnostic events from distributed
//! reporter applications.
//!
//! The DFM is generic over both the storage backend
//! ([`SovdFaultStateStorage`]) and the IPC transport ([`DfmTransport`]).
//! The default `iceoryx2` feature supplies `Iceoryx2Transport`.

use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, Ordering};
use std::{
    sync::{Mutex, RwLock},
    thread::{self, JoinHandle},
};

use tracing::{error, info};

use crate::{
    dfm_loop,
    enabling_condition_registry::EnablingConditionRegistry,
    fault_catalog_registry::FaultCatalogRegistry,
    fault_record_processor::FaultRecordProcessor,
    operation_cycle::{OperationCycleProvider, OperationCycleTracker},
    sovd_fault_manager::SovdFaultManager,
    sovd_fault_storage::SovdFaultStateStorage,
    transport::DfmTransport,
};
#[cfg(feature = "iceoryx2")]
use crate::{
    fault_lib_communicator::{Iceoryx2Transport, poll_query},
    query_server::DfmQueryServer,
};

/// Central DFM orchestrator, generic over storage `S` and transport `T`.
///
/// The `iceoryx2` feature provides the native `new` and `with_cycle_provider`
/// constructors. Use
/// [`with_transport`](DiagnosticFaultManager::with_transport) to inject
/// a custom [`DfmTransport`] implementation.
pub struct DiagnosticFaultManager<
    S: SovdFaultStateStorage,
    #[cfg(feature = "iceoryx2")] T: DfmTransport = Iceoryx2Transport,
    #[cfg(not(feature = "iceoryx2"))] T: DfmTransport,
> {
    shutdown: Arc<AtomicBool>,
    fault_lib_receiver_thread: Option<JoinHandle<()>>,
    storage: Arc<S>,
    registry: Arc<FaultCatalogRegistry>,
    cycle_tracker: Arc<RwLock<OperationCycleTracker>>,
    cycle_provider: Option<Arc<Mutex<Box<dyn OperationCycleProvider>>>>,
    _transport: core::marker::PhantomData<T>,
}

#[cfg(feature = "iceoryx2")]
impl<S: SovdFaultStateStorage + 'static> DiagnosticFaultManager<S, Iceoryx2Transport> {
    /// Create a new `DiagnosticFaultManager` with default iceoryx2 transport.
    ///
    /// # Panics
    ///
    /// Panics if the receiver thread cannot be spawned. This is a system-level
    /// failure that indicates a fundamentally broken environment.
    #[allow(clippy::expect_used)]
    #[tracing::instrument(skip(storage, registry))]
    pub fn new(storage: S, registry: FaultCatalogRegistry) -> Self {
        Self::with_cycle_provider(storage, registry, None)
    }

    /// Create a DFM with an explicit [`OperationCycleProvider`] and default
    /// iceoryx2 transport.
    ///
    /// When a provider is set, each DFM iteration polls it for new events
    /// and feeds them into the shared [`OperationCycleTracker`]. This is the
    /// preferred way to integrate external lifecycle signals (ECU, HPC, etc.).
    ///
    /// # Panics
    ///
    /// Panics if the receiver thread cannot be spawned.
    #[allow(clippy::expect_used)]
    pub fn with_cycle_provider(
        storage: S,
        registry: FaultCatalogRegistry,
        provider: Option<Box<dyn OperationCycleProvider>>,
    ) -> Self {
        Self::with_transport(storage, registry, provider, false, Iceoryx2Transport::new)
    }

    /// Create a DFM with query server enabled for external IPC access.
    ///
    /// When enabled, the DFM loop polls for incoming [`DfmQueryRequest`](common::query_protocol::DfmQueryRequest)s
    /// and responds via iceoryx2 request-response on the `dfm/query` service.
    ///
    /// # Panics
    ///
    /// Panics if the receiver thread cannot be spawned.
    #[allow(clippy::expect_used)]
    pub fn with_query_server(storage: S, registry: FaultCatalogRegistry) -> Self {
        Self::with_transport(storage, registry, None, true, Iceoryx2Transport::new)
    }
}

impl<S: SovdFaultStateStorage + 'static, T: DfmTransport> DiagnosticFaultManager<S, T> {
    /// Create a DFM with a custom [`DfmTransport`] implementation.
    ///
    /// `transport_factory` is called on the worker thread to create the
    /// transport (some transports, e.g. iceoryx2, must be created on the
    /// thread that will use them).
    ///
    /// When `enable_query_server` is `true`, the worker also starts the native
    /// query server on a separate iceoryx2 node. Set it to `false` in builds
    /// without iceoryx2. [`Self::query_api`] works in both configurations.
    ///
    /// # Panics
    ///
    /// Panics if the receiver thread cannot be spawned, or if `enable_query_server`
    /// is `true` and the `iceoryx2` feature is disabled.
    #[allow(clippy::expect_used)]
    pub fn with_transport(
        storage: S,
        registry: FaultCatalogRegistry,
        provider: Option<Box<dyn OperationCycleProvider>>,
        enable_query_server: bool,
        transport_factory: impl FnOnce() -> T + Send + 'static,
    ) -> Self {
        #[cfg(not(feature = "iceoryx2"))]
        assert!(
            !enable_query_server,
            "enable_query_server requires the iceoryx2 feature"
        );

        let shutdown = Arc::new(AtomicBool::new(false));
        let storage = Arc::new(storage);
        let registry = Arc::new(registry);
        let cycle_tracker = Arc::new(RwLock::new(OperationCycleTracker::new()));
        let processor = FaultRecordProcessor::new(
            Arc::clone(&storage),
            Arc::clone(&registry),
            Arc::clone(&cycle_tracker),
        );

        let cycle_provider: Option<Arc<Mutex<Box<dyn OperationCycleProvider>>>> =
            provider.map(|p| Arc::new(Mutex::new(p)));
        let worker_cycle_provider = cycle_provider.clone();
        let worker_cycle_tracker = Arc::clone(&cycle_tracker);
        #[cfg(feature = "iceoryx2")]
        let query_context = enable_query_server
            .then(|| SovdFaultManager::new(Arc::clone(&storage), Arc::clone(&registry)));

        let worker_shutdown = Arc::clone(&shutdown);
        let handle: JoinHandle<()> = thread::Builder::new()
            .name("fault_lib_receiver_thread".into())
            .spawn(move || {
                let mut ec_registry = EnablingConditionRegistry::new();
                let transport = transport_factory();

                #[cfg(feature = "iceoryx2")]
                let query_server = query_context.and_then(start_query_server);

                let poll = || {
                    #[cfg(feature = "iceoryx2")]
                    poll_query(query_server.as_ref());
                };

                dfm_loop::run(
                    &transport,
                    &worker_shutdown,
                    &mut { processor },
                    &mut ec_registry,
                    worker_cycle_provider.as_ref(),
                    &worker_cycle_tracker,
                    dfm_loop::DEFAULT_DFM_CYCLE_TIME,
                    poll,
                );
            })
            .expect("Failed to spawn the fault_lib_receiver_thread");

        Self {
            shutdown,
            fault_lib_receiver_thread: Some(handle),
            storage,
            registry,
            cycle_tracker,
            cycle_provider,
            _transport: core::marker::PhantomData,
        }
    }

    /// Provides shared access to the operation cycle tracker.
    ///
    /// External lifecycle events (power-on, ignition, etc.) should use this
    /// to increment the appropriate cycle counters, which in turn drive
    /// fault aging/reset evaluation.
    #[must_use]
    pub fn cycle_tracker(&self) -> &Arc<RwLock<OperationCycleTracker>> {
        &self.cycle_tracker
    }

    /// Provides shared access to the operation cycle provider, if one was set.
    #[must_use]
    pub fn cycle_provider(&self) -> Option<&Arc<Mutex<Box<dyn OperationCycleProvider>>>> {
        self.cycle_provider.as_ref()
    }

    #[must_use]
    pub fn create_sovd_fault_manager(&self) -> SovdFaultManager<S> {
        SovdFaultManager::new(Arc::clone(&self.storage), Arc::clone(&self.registry))
    }

    /// Returns a [`DirectDfmQuery`](crate::DirectDfmQuery), the in-process
    /// implementation of [`DfmQueryApi`](crate::DfmQueryApi).
    ///
    /// This is the preferred way to obtain a query API handle when the SOVD
    /// consumer runs in the same process as the DFM.
    #[must_use]
    pub fn query_api(&self) -> crate::query_api::DirectDfmQuery<S> {
        crate::query_api::DirectDfmQuery::new(Arc::clone(&self.storage), Arc::clone(&self.registry))
    }
}

#[cfg(feature = "iceoryx2")]
fn start_query_server<S: SovdFaultStateStorage>(
    sovd: SovdFaultManager<S>,
) -> Option<DfmQueryServer<S>> {
    let node = match iceoryx2::node::NodeBuilder::new()
        .create::<common::ipc_service_type::ServiceType>()
    {
        Ok(node) => node,
        Err(e) => {
            error!("Failed to create query server node, query/clear disabled: {e}");
            return None;
        }
    };
    match DfmQueryServer::new(&node, sovd) {
        Ok(server) => Some(server),
        Err(e) => {
            error!("Failed to create DfmQueryServer, query/clear disabled: {e}");
            None
        }
    }
}

/// Timeout for joining the receiver thread during drop.
const DROP_JOIN_TIMEOUT: core::time::Duration = core::time::Duration::from_secs(2);

impl<S: SovdFaultStateStorage, T: DfmTransport> Drop for DiagnosticFaultManager<S, T> {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);

        if let Some(handle) = self.fault_lib_receiver_thread.take() {
            info!("Joining fault_lib_receiver_thread");
            let (join_tx, join_rx) = std::sync::mpsc::channel();
            thread::spawn(move || {
                let result = handle.join();
                let _ = join_tx.send(result);
            });

            match join_rx.recv_timeout(DROP_JOIN_TIMEOUT) {
                Ok(Ok(())) => info!("fault_lib_receiver_thread done"),
                Ok(Err(err)) => error!("fault_lib_receiver_thread panicked: {err:?}"),
                Err(_) => error!(
                    "fault_lib_receiver_thread did not exit within {DROP_JOIN_TIMEOUT:?}, abandoning"
                ),
            }
        }
    }
}

#[cfg(test)]
mod custom_transport_tests {
    use core::time::Duration;
    use std::sync::mpsc;

    use common::{
        enabling_condition::EnablingConditionNotification, sink_error::SinkError,
        types::DiagnosticEvent,
    };

    use super::*;
    use crate::{dfm_test_utils::InMemoryStorage, query_api::DfmQueryApi};

    struct IdleTransport;

    impl DfmTransport for IdleTransport {
        fn receive_event(&self) -> Result<Option<DiagnosticEvent>, SinkError> {
            Ok(None)
        }

        fn publish_hash_response(&self, _: bool) -> Result<(), SinkError> {
            Ok(())
        }

        fn publish_ec_notification(
            &self,
            _: EnablingConditionNotification,
        ) -> Result<(), SinkError> {
            Ok(())
        }

        fn wait(&self, _: Duration) -> Result<bool, SinkError> {
            Ok(false)
        }
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn custom_transport_is_created_on_worker_and_direct_query_is_available() {
        let (worker_tx, worker_rx) = mpsc::channel();
        let dfm = DiagnosticFaultManager::with_transport(
            InMemoryStorage::new(),
            FaultCatalogRegistry::new(vec![]),
            None,
            false,
            move || {
                worker_tx.send(thread::current().id()).unwrap();
                IdleTransport
            },
        );
        assert_ne!(
            worker_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            thread::current().id()
        );
        assert!(dfm.query_api().get_all_faults("missing").is_err());
        drop(dfm);
    }

    #[cfg(not(feature = "iceoryx2"))]
    #[test]
    fn requesting_native_query_without_feature_fails_before_worker_creation() {
        let (called_tx, called_rx) = mpsc::channel();
        let result = std::panic::catch_unwind(|| {
            DiagnosticFaultManager::with_transport(
                InMemoryStorage::new(),
                FaultCatalogRegistry::new(vec![]),
                None,
                true,
                move || {
                    let _ = called_tx.send(());
                    IdleTransport
                },
            )
        });
        assert!(result.is_err());
        assert_eq!(called_rx.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    }
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(all(test, not(miri), feature = "iceoryx2"))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use serial_test::serial;

    use super::*;
    use crate::{dfm_test_utils::*, operation_cycle::ManualCycleProvider};

    /// Unwrap Arc<FaultCatalogRegistry> from test helpers into owned value.
    fn owned_registry() -> FaultCatalogRegistry {
        Arc::try_unwrap(make_text_registry())
            .ok()
            .expect("Arc has exactly one strong ref")
    }

    // ---------- Wiring and construction ----------

    #[test]
    #[serial(ipc)]
    fn dfm_creates_and_drops_cleanly() {
        let dfm = DiagnosticFaultManager::new(InMemoryStorage::new(), owned_registry());

        // No cycle provider when created with new()
        assert!(dfm.cycle_provider().is_none());

        // Drop should cleanly shut down the receiver thread
        drop(dfm);
    }

    // ---------- with_cycle_provider ----------

    #[test]
    #[serial(ipc)]
    fn dfm_with_cycle_provider_stores_provider() {
        let provider = ManualCycleProvider::new();
        let dfm = DiagnosticFaultManager::with_cycle_provider(
            InMemoryStorage::new(),
            owned_registry(),
            Some(Box::new(provider)),
        );

        assert!(dfm.cycle_provider().is_some());
        drop(dfm);
    }

    #[test]
    #[serial(ipc)]
    fn dfm_without_cycle_provider_returns_none() {
        let dfm = DiagnosticFaultManager::with_cycle_provider(
            InMemoryStorage::new(),
            owned_registry(),
            None,
        );

        assert!(dfm.cycle_provider().is_none());
        drop(dfm);
    }

    // ---------- create_sovd_fault_manager ----------

    #[test]
    #[serial(ipc)]
    fn dfm_returns_sovd_fault_manager() {
        let dfm = DiagnosticFaultManager::new(InMemoryStorage::new(), owned_registry());

        let sovd_manager = dfm.create_sovd_fault_manager();
        let faults = sovd_manager.get_all_faults("test_entity").unwrap();
        assert_eq!(
            faults.len(),
            2,
            "Should return all descriptors from catalog"
        );

        drop(dfm);
    }

    // ---------- cycle_tracker ----------

    #[test]
    #[serial(ipc)]
    fn dfm_cycle_tracker_is_accessible() {
        let dfm = DiagnosticFaultManager::new(InMemoryStorage::new(), owned_registry());

        let tracker = dfm.cycle_tracker();
        // Should be able to read from the tracker
        let read = tracker.read().unwrap();
        assert_eq!(read.get("power"), 0, "Empty tracker has no cycles");
        drop(read);

        // Should be able to write to the tracker
        let mut write = tracker.write().unwrap();
        write.increment("power");
        assert_eq!(write.get("power"), 1);
        drop(write);

        drop(dfm);
    }

    // ---------- Shutdown behavior ----------

    #[test]
    #[serial(ipc)]
    fn dfm_shutdown_is_idempotent() {
        // Create and immediately drop multiple times — should not panic
        let dfm1 = DiagnosticFaultManager::new(InMemoryStorage::new(), owned_registry());
        drop(dfm1);

        let dfm2 = DiagnosticFaultManager::new(InMemoryStorage::new(), owned_registry());
        drop(dfm2);
    }
}
