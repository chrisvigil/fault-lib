// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)
#![allow(clippy::unwrap_used)]

use crate::{
    dfm_test_utils::{InMemoryStorage, make_path, make_record, make_registry},
    diagnostic_fault_manager::DiagnosticFaultManager,
    query_api::DfmQueryApi,
    query_service::{DfmQueryService, QueryServiceFactory},
    sovd_fault_manager::SovdFaultManager,
    transport::DfmTransport,
};
use alloc::{rc::Rc, sync::Arc};
use common::{
    fault::{FaultId, LifecycleStage},
    sink_error::SinkError,
    types::DiagnosticEvent,
};
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

struct Endpoint {
    events: mpsc::Receiver<DiagnosticEvent>,
    dropped: mpsc::Sender<thread::ThreadId>,
    owner: thread::ThreadId,
}
impl Drop for Endpoint {
    fn drop(&mut self) {
        assert_eq!(self.owner, thread::current().id());
        self.dropped.send(self.owner).unwrap();
    }
}
impl DfmTransport for Endpoint {
    fn receive_event(&self) -> Result<Option<DiagnosticEvent>, SinkError> {
        assert_eq!(self.owner, thread::current().id());
        Ok(self.events.try_recv().ok())
    }
    fn publish_hash_response(&self, _: bool) -> Result<(), SinkError> {
        Ok(())
    }
    fn publish_ec_notification(
        &self,
        _: common::EnablingConditionNotification,
    ) -> Result<(), SinkError> {
        Ok(())
    }
    fn wait(&self, timeout: Duration) -> Result<bool, SinkError> {
        thread::sleep(timeout);
        Ok(true)
    }
}
impl crate::DfmProtocolTransport for Endpoint {
    fn poll_catalog_requests(
        &self,
        _: &dyn Fn(&common::reporter_protocol::CatalogVerificationRequest) -> bool,
    ) -> Result<(), SinkError> {
        Ok(())
    }
}

#[test]
fn paired_factory_failure_is_reported_without_native_features() {
    let parent = thread::current().id();
    let result = DiagnosticFaultManager::<_, Endpoint>::try_with_protocol_transport(
        InMemoryStorage::new(),
        Arc::try_unwrap(make_registry()).ok().unwrap(),
        None,
        None,
        move || {
            assert_ne!(thread::current().id(), parent);
            Err(SinkError::TransportDown)
        },
    );
    assert!(matches!(
        result,
        Err(crate::DfmInitError::Transport(SinkError::TransportDown))
    ));
}
struct Query {
    manager: SovdFaultManager<InMemoryStorage>,
    commands: mpsc::Receiver<bool>,
    replies: mpsc::Sender<bool>,
    dropped: mpsc::Sender<thread::ThreadId>,
    owner: thread::ThreadId,
    _local: Rc<()>,
}
impl DfmQueryService for Query {
    fn poll(&self) -> Result<(), SinkError> {
        assert_eq!(self.owner, thread::current().id());
        if let Ok(clear) = self.commands.try_recv() {
            if clear {
                self.manager.delete_all_faults("test_entity").unwrap();
            }
            let (fault, _) = self.manager.get_fault("test_entity", "0x2A").unwrap();
            self.replies
                .send(fault.typed_status.unwrap().test_failed == Some(true))
                .unwrap();
        }
        Ok(())
    }
}
impl Drop for Query {
    fn drop(&mut self) {
        assert_eq!(self.owner, thread::current().id());
        self.dropped.send(self.owner).unwrap();
    }
}

#[test]
fn custom_query_shares_storage_and_worker_affinity() {
    let parent = thread::current().id();
    let (events, received) = mpsc::channel();
    let (dropped, drops) = mpsc::channel();
    let query_dropped = dropped.clone();
    let (commands, requests) = mpsc::channel();
    let (replies, responses) = mpsc::channel();
    let (created, creation) = mpsc::channel();
    let query: QueryServiceFactory<InMemoryStorage> = Box::new(move |manager| {
        let owner = thread::current().id();
        assert_ne!(owner, parent);
        created.send(owner).unwrap();
        Ok(Box::new(Query {
            manager,
            commands: requests,
            replies,
            dropped: query_dropped,
            owner,
            _local: Rc::new(()),
        }))
    });
    let dfm = DiagnosticFaultManager::with_transport(
        InMemoryStorage::new(),
        Arc::try_unwrap(make_registry()).ok().unwrap(),
        None,
        Some(query),
        move || Endpoint {
            events: received,
            dropped,
            owner: thread::current().id(),
        },
    );
    let worker = creation.recv_timeout(Duration::from_secs(1)).unwrap();
    events
        .send(DiagnosticEvent::Fault((
            make_path("test_entity"),
            make_record(FaultId::Numeric(42), LifecycleStage::Failed),
        )))
        .unwrap();
    let direct = dfm.query_api();
    let deadline = Instant::now() + Duration::from_secs(1);
    while direct
        .get_fault("test_entity", "0x2A")
        .unwrap()
        .0
        .typed_status
        .unwrap()
        .test_failed
        != Some(true)
    {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(2));
    }
    commands.send(false).unwrap();
    assert!(responses.recv_timeout(Duration::from_secs(1)).unwrap());
    commands.send(true).unwrap();
    assert!(!responses.recv_timeout(Duration::from_secs(1)).unwrap());
    assert_ne!(
        direct
            .get_fault("test_entity", "0x2A")
            .unwrap()
            .0
            .typed_status
            .unwrap()
            .test_failed,
        Some(true)
    );
    drop(dfm);
    assert_eq!(drops.recv_timeout(Duration::from_secs(1)).unwrap(), worker);
    assert_eq!(drops.recv_timeout(Duration::from_secs(1)).unwrap(), worker);
}

#[test]
fn failed_query_factory_does_not_disable_reporting_or_direct_queries() {
    let (events, received) = mpsc::channel();
    let (dropped, _drops) = mpsc::channel();
    let dfm = DiagnosticFaultManager::with_transport(
        InMemoryStorage::new(),
        Arc::try_unwrap(make_registry()).ok().unwrap(),
        None,
        Some(Box::new(|_| Err(SinkError::TransportDown))),
        move || Endpoint {
            events: received,
            dropped,
            owner: thread::current().id(),
        },
    );
    events
        .send(DiagnosticEvent::Fault((
            make_path("test_entity"),
            make_record(FaultId::Numeric(42), LifecycleStage::Failed),
        )))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    while dfm
        .query_api()
        .get_fault("test_entity", "0x2A")
        .unwrap()
        .0
        .typed_status
        .unwrap()
        .test_failed
        != Some(true)
    {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(2));
    }
}
