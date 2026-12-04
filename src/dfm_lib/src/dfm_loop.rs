// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

use alloc::sync::Arc;
use core::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use std::sync::{Mutex, PoisonError, RwLock};

use common::{enabling_condition::EnablingConditionNotification, types::DiagnosticEvent};
use tracing::{error, info};

use crate::{
    enabling_condition_registry::EnablingConditionRegistry,
    fault_record_processor::FaultRecordProcessor,
    operation_cycle::{OperationCycleProvider, OperationCycleTracker},
    sovd_fault_storage::SovdFaultStateStorage,
    transport::DfmTransport,
};

pub(crate) const DEFAULT_DFM_CYCLE_TIME: Duration = Duration::from_millis(10);

#[allow(clippy::too_many_arguments)]
pub(crate) fn run<T: DfmTransport, S: SovdFaultStateStorage>(
    transport: &T,
    shutdown: &AtomicBool,
    processor: &mut FaultRecordProcessor<S>,
    ec_registry: &mut EnablingConditionRegistry,
    cycle_provider: Option<&Arc<Mutex<Box<dyn OperationCycleProvider>>>>,
    cycle_tracker: &Arc<RwLock<OperationCycleTracker>>,
    cycle_time: Duration,
    mut poll_query: impl FnMut(),
) {
    info!("DFM transport listening...");
    while !shutdown.load(Ordering::Acquire) {
        match transport.wait(cycle_time) {
            Ok(true) => {}
            Ok(false) => {
                info!("Transport node died, exiting DFM loop");
                break;
            }
            Err(e) => {
                error!("Transport wait error: {e:?}");
                break;
            }
        }

        if let Some(provider) = cycle_provider {
            let events = provider
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .poll();
            if !events.is_empty() {
                let mut tracker = cycle_tracker
                    .write()
                    .unwrap_or_else(PoisonError::into_inner);
                for name in tracker.apply_events(&events) {
                    tracing::trace!("Operation cycle '{name}' incremented via provider");
                }
            }
        }

        loop {
            let event = match transport.receive_event() {
                Ok(Some(event)) => event,
                Ok(None) => break,
                Err(e) => {
                    error!("IPC receive error: {e:?}");
                    break;
                }
            };
            match event {
                // Conditions inform monitors; they do not gate DFM record processing.
                DiagnosticEvent::Fault((path, fault)) => {
                    info!("Received new fault ID: {:?}", fault.id);
                    processor.process_record(&path, &fault);
                }
                DiagnosticEvent::Hash((path, hash_sum)) => {
                    let result = processor.check_hash_sum(&path, &hash_sum);
                    info!("Received hash: {hash_sum:?}");
                    if let Err(e) = transport.publish_hash_response(result) {
                        error!("Failed to publish hash response: {e:?}");
                    }
                }
                DiagnosticEvent::EnablingConditionRegister(entity) => {
                    let entity = entity.to_string();
                    info!("Received enabling condition registration: {entity}");
                    ec_registry.register(&entity);
                }
                DiagnosticEvent::EnablingConditionStatusChange((id, status)) => {
                    let id_str = id.to_string();
                    info!("Received enabling condition status change: {id_str} -> {status:?}");
                    if let Some(status) = ec_registry.update_status(&id_str, status)
                        && let Err(e) = transport
                            .publish_ec_notification(EnablingConditionNotification { id, status })
                    {
                        error!("Failed to publish EC notification for '{id_str}': {e:?}");
                    }
                }
            }
        }

        poll_query();
    }
    info!("DFM transport loop shutdown complete");
}
