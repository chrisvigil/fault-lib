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

//! IPC communication layer between reporter applications and the DFM.
//!
//! [`Iceoryx2Transport`] is the default [`DfmTransport`](crate::transport::DfmTransport)
//! implementation that uses iceoryx2 zero-copy shared memory for:
//! - **Diagnostic events** — fault reports, hash checks, enabling-condition
//!   registrations/status changes.
//! - **Hash-check responses** — sent back to reporters after catalog
//!   verification.
//! - **Enabling-condition notifications** — broadcast to all `FaultLib`
//!   instances when a condition status changes.
//!
//! The generic [`run_dfm_loop`] function drives the DFM event loop using
//! any `DfmTransport` implementation, enabling alternative transports
//! (in-memory channels, network-based, etc.) without modifying the core
//! DFM logic.

use alloc::sync::Arc;
use core::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use common::{
    enabling_condition::EnablingConditionNotification, sink_error::SinkError,
    types::DiagnosticEvent,
};
use tracing::info;

use crate::{
    enabling_condition_registry::EnablingConditionRegistry,
    fault_record_processor::FaultRecordProcessor,
    query_server::DfmQueryServer,
    sovd_fault_storage::SovdFaultStateStorage,
    transport::{DfmProtocolTransport, DfmTransport},
};

/// Default DFM cycle time used by [`Iceoryx2Transport`].
pub const DEFAULT_DFM_CYCLE_TIME: Duration = Duration::from_millis(10);

pub use fault_transport_iceoryx2::{Iceoryx2Transport, TransportInitError};

/// Optional extensions for the DFM event loop.
///
/// Groups optional services to avoid growing `run_dfm_loop`'s parameter list
/// each time a new capability is added.
pub struct DfmLoopExtensions<'a, S: SovdFaultStateStorage> {
    /// Query server for handling external SOVD query/clear requests.
    pub query_server: Option<&'a DfmQueryServer<S>>,
}

/// Run the DFM event loop using a generic [`DfmTransport`].
///
/// This is the core DFM run-loop extracted from the former
/// `FaultLibCommunicator::run_with_provider`. It is transport-agnostic:
/// any implementation of [`DfmTransport`] can be used.
///
/// The loop polls for events at `cycle_time` intervals (default:
/// [`DEFAULT_DFM_CYCLE_TIME`]) and processes them through the
/// `FaultRecordProcessor` and `EnablingConditionRegistry`.
#[allow(clippy::too_many_arguments)]
pub fn run_dfm_loop<T: DfmTransport, S: SovdFaultStateStorage>(
    transport: &T,
    shutdown: &AtomicBool,
    processor: &mut FaultRecordProcessor<S>,
    ec_registry: &mut EnablingConditionRegistry,
    cycle_provider: Option<
        &Arc<std::sync::Mutex<Box<dyn crate::operation_cycle::OperationCycleProvider>>>,
    >,
    cycle_tracker: &Arc<std::sync::RwLock<crate::operation_cycle::OperationCycleTracker>>,
    cycle_time: Duration,
    extensions: &DfmLoopExtensions<'_, S>,
) {
    run_dfm_loop_with_catalogs(
        transport,
        shutdown,
        processor,
        ec_registry,
        cycle_provider,
        cycle_tracker,
        cycle_time,
        extensions,
        |_, _| Ok(()),
    );
}

/// Run the paired protocol while keeping fault/condition processing shared with
/// the legacy loop. Query/clear remains a separate optional extension.
#[allow(clippy::too_many_arguments)]
pub fn run_protocol_dfm_loop<T: DfmProtocolTransport, S: SovdFaultStateStorage>(
    transport: &T,
    shutdown: &AtomicBool,
    processor: &mut FaultRecordProcessor<S>,
    ec_registry: &mut EnablingConditionRegistry,
    cycle_provider: Option<
        &Arc<std::sync::Mutex<Box<dyn crate::operation_cycle::OperationCycleProvider>>>,
    >,
    cycle_tracker: &Arc<std::sync::RwLock<crate::operation_cycle::OperationCycleTracker>>,
    cycle_time: Duration,
    extensions: &DfmLoopExtensions<'_, S>,
) {
    run_dfm_loop_with_catalogs(
        transport,
        shutdown,
        processor,
        ec_registry,
        cycle_provider,
        cycle_tracker,
        cycle_time,
        extensions,
        |transport, processor| {
            transport.poll_catalog_requests(&|request| {
                processor.check_hash_sum(&request.catalog_id, &request.hash)
            })
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn run_dfm_loop_with_catalogs<T: DfmTransport, S: SovdFaultStateStorage>(
    transport: &T,
    shutdown: &AtomicBool,
    processor: &mut FaultRecordProcessor<S>,
    ec_registry: &mut EnablingConditionRegistry,
    cycle_provider: Option<
        &Arc<std::sync::Mutex<Box<dyn crate::operation_cycle::OperationCycleProvider>>>,
    >,
    cycle_tracker: &Arc<std::sync::RwLock<crate::operation_cycle::OperationCycleTracker>>,
    cycle_time: Duration,
    extensions: &DfmLoopExtensions<'_, S>,
    poll_catalogs: impl Fn(&T, &FaultRecordProcessor<S>) -> Result<(), SinkError>,
) {
    info!("DFM transport listening...");
    while !shutdown.load(Ordering::Acquire) {
        // Wait for one cycle. Returns false if the transport node died.
        match transport.wait(cycle_time) {
            Ok(true) => {}
            Ok(false) => {
                info!("Transport node died, exiting DFM loop");
                break;
            }
            Err(e) => {
                tracing::error!("Transport wait error: {e:?}");
                break;
            }
        }

        // Poll operation-cycle provider (if attached) and apply events.
        if let Some(provider_arc) = cycle_provider {
            // Mutex lock scope is intentionally narrow to avoid holding
            // the lock while processing IPC messages.
            let events = {
                let mut provider = provider_arc
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                provider.poll()
            };
            if !events.is_empty() {
                let mut tracker = cycle_tracker
                    .write()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let incremented = tracker.apply_events(&events);
                for name in &incremented {
                    tracing::trace!("Operation cycle '{name}' incremented via provider");
                }
            }
        }

        if let Err(e) = poll_catalogs(transport, processor) {
            tracing::error!("Catalog protocol error: {e:?}");
        }

        // Drain all available messages
        loop {
            let event = match transport.receive_event() {
                Ok(Some(e)) => e,
                Ok(None) => break, // no more messages
                Err(e) => {
                    tracing::error!("IPC receive error: {e:?}");
                    break;
                }
            };
            match &event {
                // NOTE: Enabling conditions are informational (monitor/callback pattern),
                // not enforcement gates. Faults are processed regardless of condition
                // status. If gating is needed, check ec_registry.is_condition_met()
                // before process_record() and skip with a trace! log.
                DiagnosticEvent::Fault((path, fault)) => {
                    info!("Received new fault ID: {:?}", fault.id);
                    processor.process_record(path, fault);
                }
                DiagnosticEvent::Hash((path, hash_sum)) => {
                    let result = processor.check_hash_sum(path, hash_sum);
                    info!("Received hash: {hash_sum:?}");
                    transport.publish_hash_response(result).unwrap_or_else(|e| {
                        tracing::error!("Failed to publish hash response: {e:?}");
                    });
                }
                DiagnosticEvent::EnablingConditionRegister(entity) => {
                    let entity_str = entity.to_string();
                    info!("Received enabling condition registration: {entity_str}");
                    ec_registry.register(&entity_str);
                }
                DiagnosticEvent::EnablingConditionStatusChange((id, status)) => {
                    let id_str = id.to_string();
                    info!("Received enabling condition status change: {id_str} -> {status:?}");
                    if let Some(new_status) = ec_registry.update_status(&id_str, *status) {
                        // Broadcast notification to all FaultLib subscribers
                        let notification = EnablingConditionNotification {
                            id: *id,
                            status: new_status,
                        };
                        if let Err(e) = transport.publish_ec_notification(notification) {
                            tracing::error!(
                                "Failed to publish EC notification for '{id_str}': {e:?}"
                            );
                        }
                    }
                }
            }
        }

        // Process query requests (SOVD query/clear from external apps)
        if let Some(qs) = extensions.query_server
            && let Err(e) = qs.poll()
        {
            tracing::error!("Query server poll error: {e:?}");
        }
    }
    info!("DFM transport loop shutdown complete");
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
#[cfg(not(miri))]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::arithmetic_side_effects,
    clippy::match_wild_err_arm
)]
mod tests {
    use fault_transport_iceoryx2::{
        codec::encode_event,
        service_names::ServiceType,
        wire::{WireDiagnosticEvent, WireEnablingConditionNotification},
    };
    use iceoryx2::prelude::{NodeBuilder, ServiceName};
    use std::{
        sync::{Arc, atomic::AtomicU32},
        thread,
        time::Duration,
    };

    use common::{
        fault::{FaultId, LifecycleStage},
        types::{LongString, to_static_short_string},
    };
    use serial_test::serial;

    use super::*;
    use crate::{
        dfm_test_utils::*, enabling_condition_registry::EnablingConditionRegistry,
        fault_record_processor::FaultRecordProcessor, sovd_fault_storage::SovdFaultStateStorage,
    };

    static TEST_COUNTER: AtomicU32 = AtomicU32::new(0);

    struct TestServiceNames {
        event: String,
        ec_notification: String,
    }
    trait TestTransport {
        fn with_test_services(names: &TestServiceNames) -> Self;
    }
    impl TestTransport for Iceoryx2Transport {
        fn with_test_services(names: &TestServiceNames) -> Self {
            Self::with_service_names(
                &names.event,
                &format!("{}/catalog", names.event),
                &names.ec_notification,
            )
            .unwrap()
        }
    }

    fn unique_service_names(prefix: &str) -> TestServiceNames {
        let id = TEST_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let pid = std::process::id();
        TestServiceNames {
            event: format!("test/{prefix}/{pid}/{id}/event"),
            ec_notification: format!("test/{prefix}/{pid}/{id}/ec"),
        }
    }

    /// Send an event to the communicator via a publisher on the same service name.
    fn send_event(svc_name: &str, event: &DiagnosticEvent) {
        let node = NodeBuilder::new().create::<ServiceType>().expect("node");
        let svc = ServiceName::new(svc_name).expect("svc name");
        let service = node
            .service_builder(&svc)
            .publish_subscribe::<WireDiagnosticEvent>()
            .open_or_create()
            .expect("event service");
        let publisher = service.publisher_builder().create().expect("publisher");
        // Allow iceoryx2 discovery to complete before publishing
        thread::sleep(Duration::from_millis(50));
        let sample = publisher.loan_uninit().expect("loan");
        let sample = sample.write_payload(encode_event(event).unwrap());
        sample.send().expect("send");
    }

    // ---------- Startup / Shutdown ----------

    #[test]
    #[serial(ipc)]
    fn saturated_condition_subscriber_does_not_block_dfm() {
        let names = unique_service_names("saturated_condition");
        let node = NodeBuilder::new().create::<ServiceType>().unwrap();
        let name = ServiceName::new(&names.ec_notification).unwrap();
        let service = node
            .service_builder(&name)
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
        let worker = thread::spawn(move || {
            let transport = Iceoryx2Transport::with_test_services(&names);
            let notification = EnablingConditionNotification {
                id: to_static_short_string("condition").unwrap(),
                status: common::enabling_condition::EnablingConditionStatus::Active,
            };
            transport
                .publish_ec_notification(notification.clone())
                .unwrap();
            transport.publish_ec_notification(notification).unwrap();
            tx.send(()).unwrap();
        });
        let completed = rx.recv_timeout(Duration::from_millis(300));
        // Release a blocked old implementation before asserting, so RED cannot hang.
        while subscriber.receive().unwrap().is_some() {}
        worker.join().unwrap();
        assert!(
            completed.is_ok(),
            "condition broadcasting blocked on a full subscriber"
        );
    }

    #[test]
    #[serial(ipc)]
    fn communicator_starts_and_shuts_down() {
        let names = unique_service_names("start_stop");
        let transport = Iceoryx2Transport::with_test_services(&names);
        let storage = Arc::new(InMemoryStorage::new());
        let registry = make_registry();
        let cycle_tracker = make_cycle_tracker();
        let processor = FaultRecordProcessor::new(storage, registry, Arc::clone(&cycle_tracker));
        let mut ec_registry = EnablingConditionRegistry::new();

        let shutdown = Arc::new(AtomicBool::new(false));
        let shutdown_clone = Arc::clone(&shutdown);

        let handle = thread::spawn(move || {
            run_dfm_loop(
                &transport,
                &shutdown_clone,
                &mut { processor },
                &mut ec_registry,
                None,
                &cycle_tracker,
                DEFAULT_DFM_CYCLE_TIME,
                &DfmLoopExtensions { query_server: None },
            );
        });

        // Let it run briefly
        thread::sleep(Duration::from_millis(50));
        shutdown.store(true, Ordering::Release);

        let (join_tx, join_rx) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let _ = join_tx.send(handle.join());
        });

        match join_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => {}
            Ok(Err(e)) => std::panic::resume_unwind(e),
            Err(_) => panic!("Communicator did not shut down within 5 seconds"),
        }
    }

    // ---------- Fault Event Processing ----------

    #[test]
    #[serial(ipc)]
    fn communicator_processes_fault_event() {
        let names = unique_service_names("fault_event");
        let transport = Iceoryx2Transport::with_test_services(&names);
        let storage = Arc::new(InMemoryStorage::new());
        let registry = make_registry();
        let cycle_tracker = make_cycle_tracker();
        let processor =
            FaultRecordProcessor::new(Arc::clone(&storage), registry, Arc::clone(&cycle_tracker));
        let mut ec_registry = EnablingConditionRegistry::new();

        let shutdown = Arc::new(AtomicBool::new(false));
        let shutdown_clone = Arc::clone(&shutdown);

        let handle = thread::spawn(move || {
            run_dfm_loop(
                &transport,
                &shutdown_clone,
                &mut { processor },
                &mut ec_registry,
                None,
                &cycle_tracker,
                DEFAULT_DFM_CYCLE_TIME,
                &DfmLoopExtensions { query_server: None },
            );
        });

        // Give the communicator time to start listening
        thread::sleep(Duration::from_millis(100));

        // Send a fault event via IPC
        let path = LongString::from_str_truncated("test_entity").unwrap();
        let record = make_record(FaultId::Numeric(42), LifecycleStage::Failed);
        let event = DiagnosticEvent::Fault((path, record));
        send_event(&names.event, &event);

        // Wait for processing
        thread::sleep(Duration::from_millis(200));
        shutdown.store(true, Ordering::Release);

        let (join_tx, join_rx) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let _ = join_tx.send(handle.join());
        });
        join_rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap();

        // Verify the fault was stored
        let state = storage.get("test_entity", &FaultId::Numeric(42)).unwrap();
        assert!(
            state.is_some(),
            "Communicator should have processed the fault event"
        );
        let state = state.unwrap();
        assert!(state.test_failed);
        assert!(state.confirmed_dtc);
    }

    // ---------- Enabling Condition Registration ----------

    #[test]
    #[serial(ipc)]
    fn communicator_handles_ec_registration() {
        let names = unique_service_names("ec_reg");
        let transport = Iceoryx2Transport::with_test_services(&names);
        let storage = Arc::new(InMemoryStorage::new());
        let registry = make_registry();
        let cycle_tracker = make_cycle_tracker();
        let processor = FaultRecordProcessor::new(storage, registry, Arc::clone(&cycle_tracker));

        let ec_registry = Arc::new(std::sync::Mutex::new(EnablingConditionRegistry::new()));
        let ec_for_thread = Arc::clone(&ec_registry);

        let shutdown = Arc::new(AtomicBool::new(false));
        let shutdown_clone = Arc::clone(&shutdown);

        let handle = thread::spawn(move || {
            let mut ec = ec_for_thread.lock().unwrap();
            run_dfm_loop(
                &transport,
                &shutdown_clone,
                &mut { processor },
                &mut ec,
                None,
                &cycle_tracker,
                DEFAULT_DFM_CYCLE_TIME,
                &DfmLoopExtensions { query_server: None },
            );
        });

        thread::sleep(Duration::from_millis(50));

        // Send EC registration event
        let entity = to_static_short_string("engine.running").unwrap();
        let event = DiagnosticEvent::EnablingConditionRegister(entity);
        send_event(&names.event, &event);

        thread::sleep(Duration::from_millis(100));
        shutdown.store(true, Ordering::Release);

        let (join_tx, join_rx) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let _ = join_tx.send(handle.join());
        });
        join_rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap();
    }

    // ---------- Immediate Shutdown ----------

    #[test]
    #[serial(ipc)]
    fn communicator_exits_immediately_on_shutdown() {
        let names = unique_service_names("immediate_stop");
        let transport = Iceoryx2Transport::with_test_services(&names);
        let storage = Arc::new(InMemoryStorage::new());
        let registry = make_registry();
        let cycle_tracker = make_cycle_tracker();
        let processor = FaultRecordProcessor::new(storage, registry, Arc::clone(&cycle_tracker));
        let mut ec_registry = EnablingConditionRegistry::new();

        // Pre-set shutdown before starting
        let shutdown = Arc::new(AtomicBool::new(true));
        let shutdown_clone = Arc::clone(&shutdown);

        let handle = thread::spawn(move || {
            run_dfm_loop(
                &transport,
                &shutdown_clone,
                &mut { processor },
                &mut ec_registry,
                None,
                &cycle_tracker,
                DEFAULT_DFM_CYCLE_TIME,
                &DfmLoopExtensions { query_server: None },
            );
        });

        let (join_tx, join_rx) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let _ = join_tx.send(handle.join());
        });

        match join_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => {}
            Ok(Err(e)) => std::panic::resume_unwind(e),
            Err(_) => panic!("Communicator should exit immediately when shutdown is pre-set"),
        }
    }

    // ---------- Multiple Messages ----------

    #[test]
    #[serial(ipc)]
    fn communicator_processes_multiple_events() {
        let names = unique_service_names("multi_event");
        let transport = Iceoryx2Transport::with_test_services(&names);
        let storage = Arc::new(InMemoryStorage::new());
        let registry = make_text_registry();
        let cycle_tracker = make_cycle_tracker();
        let processor =
            FaultRecordProcessor::new(Arc::clone(&storage), registry, Arc::clone(&cycle_tracker));
        let mut ec_registry = EnablingConditionRegistry::new();

        let shutdown = Arc::new(AtomicBool::new(false));
        let shutdown_clone = Arc::clone(&shutdown);

        let handle = thread::spawn(move || {
            run_dfm_loop(
                &transport,
                &shutdown_clone,
                &mut { processor },
                &mut ec_registry,
                None,
                &cycle_tracker,
                DEFAULT_DFM_CYCLE_TIME,
                &DfmLoopExtensions { query_server: None },
            );
        });

        thread::sleep(Duration::from_millis(100));

        // Send two fault events
        let path = LongString::from_str_truncated("test_entity").unwrap();
        let record_a = make_record(
            FaultId::Text(to_static_short_string("fault_a").unwrap()),
            LifecycleStage::Failed,
        );
        let record_b = make_record(
            FaultId::Text(to_static_short_string("fault_b").unwrap()),
            LifecycleStage::Passed,
        );
        send_event(&names.event, &DiagnosticEvent::Fault((path, record_a)));
        send_event(&names.event, &DiagnosticEvent::Fault((path, record_b)));

        thread::sleep(Duration::from_millis(200));
        shutdown.store(true, Ordering::Release);

        let (join_tx, join_rx) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let _ = join_tx.send(handle.join());
        });
        join_rx
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap();

        let state_a = storage
            .get(
                "test_entity",
                &FaultId::Text(to_static_short_string("fault_a").unwrap()),
            )
            .unwrap();
        assert!(state_a.is_some(), "fault_a should be stored");
        assert!(state_a.unwrap().test_failed);

        let state_b = storage
            .get(
                "test_entity",
                &FaultId::Text(to_static_short_string("fault_b").unwrap()),
            )
            .unwrap();
        assert!(state_b.is_some(), "fault_b should be stored");
        assert!(!state_b.unwrap().test_failed);
    }
}
