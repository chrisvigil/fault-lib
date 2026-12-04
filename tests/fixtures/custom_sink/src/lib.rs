// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

//! Standalone example of the public reporting interfaces over in-process channels.

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc, Mutex,
            atomic::{AtomicUsize, Ordering},
            mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError, TrySendError},
        },
        thread,
        time::Duration,
    };

    use common::{
        EnablingConditionNotification, EnablingConditionStatus, SourceId,
        catalog::{FaultCatalog, FaultCatalogBuilder, FaultCatalogConfig},
        fault::{
            ComplianceTag, FaultId, FaultRecord, FaultSeverity, FaultType, LifecyclePhase,
            LifecycleStage,
        },
        sink_error::SinkError,
        types::{
            DiagnosticEvent, LongString, MetadataVec, Sha256Vec, to_static_long_string,
            to_static_short_string,
        },
    };
    use dfm_lib::{
        DfmQueryApi, DfmTransport, diagnostic_fault_manager::DiagnosticFaultManager,
        fault_catalog_registry::FaultCatalogRegistry, sovd_fault_storage::KvsSovdFaultStateStorage,
    };
    use fault_lib::{
        ConditionNotifications, FaultApi, FaultSinkApi,
        api::InitError,
        fault_descriptor,
        reporter::{Reporter, ReporterApi, ReporterConfig},
    };

    const TIMEOUT: Duration = Duration::from_secs(3);
    const PATH: &str = "consumer";
    const FAULT: FaultId = FaultId::Numeric(42);

    fn enqueue<T>(sender: &SyncSender<T>, event: T) -> Result<(), SinkError> {
        sender.try_send(event).map_err(|error| match error {
            TrySendError::Full(_) => SinkError::QueueFull,
            TrySendError::Disconnected(_) => SinkError::TransportDown,
        })
    }

    struct Replies {
        hash: Mutex<Receiver<bool>>,
        conditions: Mutex<Receiver<EnablingConditionNotification>>,
    }

    struct ChannelSink {
        events: SyncSender<DiagnosticEvent>,
        replies: Arc<Replies>,
        notifications: ConditionNotifications,
        id: LongString,
        digest: Sha256Vec,
        outbound_conditions: AtomicUsize,
    }

    impl ChannelSink {
        fn deliver_condition(&self) -> EnablingConditionNotification {
            let notification = self
                .replies
                .conditions
                .lock()
                .unwrap()
                .recv_timeout(TIMEOUT)
                .unwrap();
            self.notifications.notify(notification.clone());
            notification
        }
    }

    impl FaultSinkApi for ChannelSink {
        fn publish(&self, path: &str, record: FaultRecord) -> Result<(), SinkError> {
            let path = to_static_long_string(path)
                .map_err(|_| SinkError::BadDescriptor("invalid catalog path".into()))?;
            enqueue(&self.events, DiagnosticEvent::Fault((path, record)))
        }

        fn check_fault_catalog(&self) -> Result<bool, SinkError> {
            enqueue(
                &self.events,
                DiagnosticEvent::Hash((self.id, self.digest.clone())),
            )?;
            self.replies
                .hash
                .lock()
                .unwrap()
                .recv_timeout(TIMEOUT)
                .map_err(|error| match error {
                    RecvTimeoutError::Timeout => SinkError::Timeout,
                    RecvTimeoutError::Disconnected => SinkError::TransportDown,
                })
        }

        fn send_event(&self, event: DiagnosticEvent) -> Result<(), SinkError> {
            enqueue(&self.events, event)?;
            self.outbound_conditions.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }
    }

    struct ChannelTransport {
        events: Receiver<DiagnosticEvent>,
        hash: SyncSender<bool>,
        conditions: SyncSender<EnablingConditionNotification>,
    }

    impl DfmTransport for ChannelTransport {
        fn receive_event(&self) -> Result<Option<DiagnosticEvent>, SinkError> {
            match self.events.try_recv() {
                Ok(event) => Ok(Some(event)),
                Err(TryRecvError::Empty) => Ok(None),
                Err(TryRecvError::Disconnected) => Err(SinkError::TransportDown),
            }
        }

        fn publish_hash_response(&self, response: bool) -> Result<(), SinkError> {
            enqueue(&self.hash, response)
        }

        fn publish_ec_notification(
            &self,
            notification: EnablingConditionNotification,
        ) -> Result<(), SinkError> {
            enqueue(&self.conditions, notification)
        }

        fn wait(&self, timeout: Duration) -> Result<bool, SinkError> {
            thread::park_timeout(timeout);
            Ok(true)
        }
    }

    fn catalog(version: u64) -> FaultCatalog {
        FaultCatalogBuilder::new()
            .cfg_struct(FaultCatalogConfig {
                id: PATH.into(),
                version,
                faults: vec![fault_descriptor!(
                    id = FAULT,
                    name = "Sensor failed",
                    kind = FaultType::Hardware,
                    severity = FaultSeverity::Error,
                    compliance = [ComplianceTag::SafetyCritical]
                )],
            })
            .unwrap()
            .build()
    }

    #[test]
    fn public_reporting_and_conditions_work_with_a_custom_sink() {
        let (events, incoming) = mpsc::sync_channel(8);
        let (hash, hash_replies) = mpsc::sync_channel(1);
        let (conditions, condition_replies) = mpsc::sync_channel(4);
        let replies = Arc::new(Replies {
            hash: Mutex::new(hash_replies),
            conditions: Mutex::new(condition_replies),
        });
        let dir = tempfile::tempdir().unwrap();
        let dfm = DiagnosticFaultManager::with_transport(
            KvsSovdFaultStateStorage::new(dir.path(), 0).unwrap(),
            FaultCatalogRegistry::new(vec![catalog(1)]),
            None,
            false,
            move || ChannelTransport {
                events: incoming,
                hash,
                conditions,
            },
        );

        let make_sink = |candidate: &FaultCatalog, notifications| {
            Arc::new(ChannelSink {
                events: events.clone(),
                replies: Arc::clone(&replies),
                notifications,
                id: candidate.try_id().unwrap(),
                digest: Sha256Vec::try_from(candidate.config_hash()).unwrap(),
                outbound_conditions: AtomicUsize::new(0),
            })
        };
        assert!(matches!(
            FaultApi::try_new_with_sink(catalog(2), |candidate, notifications| {
                Ok(make_sink(candidate, notifications))
            }),
            Err(InitError::CatalogVerification(_))
        ));
        let mut installed = None;
        let api = FaultApi::try_new_with_sink(catalog(1), |candidate, notifications| {
            let sink = make_sink(candidate, notifications);
            installed = Some(Arc::clone(&sink));
            Ok(sink)
        })
        .unwrap();
        let sink = installed.unwrap();

        let mut reporter = Reporter::new(
            &FAULT,
            ReporterConfig {
                source: SourceId {
                    entity: to_static_short_string(PATH).unwrap(),
                    ecu: None,
                    domain: None,
                    sw_component: None,
                    instance: None,
                },
                lifecycle_phase: LifecyclePhase::Running,
                default_env_data: MetadataVec::new(),
            },
        )
        .unwrap();
        let record = reporter.create_record(LifecycleStage::Failed);
        reporter.publish(PATH, record.clone()).unwrap();

        let local = FaultApi::get_enabling_condition("local.ready").unwrap();
        local
            .report_status(EnablingConditionStatus::Active)
            .unwrap();
        assert_eq!(sink.deliver_condition().id, *local.id());

        let (observed, updates) = mpsc::channel();
        let _monitor = FaultApi::create_fault_monitor(&["remote.ready"], move |_: &str, status| {
            observed.send(status).unwrap();
        })
        .unwrap();
        assert_eq!(
            FaultApi::get_enabling_condition_status("remote.ready"),
            None
        );
        let id = to_static_short_string("remote.ready").unwrap();
        events
            .send(DiagnosticEvent::EnablingConditionRegister(id))
            .unwrap();
        let active =
            DiagnosticEvent::EnablingConditionStatusChange((id, EnablingConditionStatus::Active));
        events.send(active.clone()).unwrap();
        events.send(active).unwrap();
        assert_eq!(sink.deliver_condition().id, id);
        assert_eq!(updates.try_recv(), Ok(EnablingConditionStatus::Active));
        assert_eq!(
            FaultApi::get_enabling_condition_status("remote.ready"),
            Some(EnablingConditionStatus::Active)
        );
        assert_eq!(sink.outbound_conditions.load(Ordering::Relaxed), 2);

        // The reply to this FIFO event proves the DFM drained all previous events.
        assert_eq!(sink.check_fault_catalog(), Ok(true));
        assert_eq!(
            replies.conditions.lock().unwrap().try_recv(),
            Err(TryRecvError::Empty)
        );
        assert_eq!(updates.try_recv(), Err(TryRecvError::Empty));
        let (fault, _) = dfm.query_api().get_fault(PATH, "0x2A").unwrap();
        assert_eq!(fault.typed_status.unwrap().test_failed, Some(true));
        assert_eq!(fault.occurrence_counter, Some(1));

        // No worker reads this queue: the first report is accepted locally, the
        // second fails immediately even though there is no DFM acknowledgement.
        let (events, _paused_delivery) = mpsc::sync_channel(1);
        let paused_sink = ChannelSink {
            events,
            replies,
            notifications: sink.notifications.clone(),
            id: sink.id,
            digest: sink.digest.clone(),
            outbound_conditions: AtomicUsize::new(0),
        };
        assert_eq!(paused_sink.publish(PATH, record.clone()), Ok(()));
        assert_eq!(paused_sink.publish(PATH, record), Err(SinkError::QueueFull));
        drop(api);
        drop(dfm);
    }
}
