// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)
//! Public consumer smoke test; no facade defaults or native reporting types.
use common::{
    EnablingConditionNotification,
    catalog::FaultCatalog,
    reporter_protocol::CatalogVerificationRequest,
    sink_error::SinkError,
    transport::{DfmProtocolTransport, DfmTransport, ReporterTransport},
    types::DiagnosticEvent,
};
use std::{sync::mpsc, time::Duration};

pub struct ReporterEndpoint {
    events: mpsc::Sender<DiagnosticEvent>,
}
impl ReporterTransport for ReporterEndpoint {
    fn publish_event(&mut self, event: &DiagnosticEvent) -> Result<(), SinkError> {
        self.events
            .send(event.clone())
            .map_err(|_| SinkError::TransportDown)
    }
    fn verify_catalog(
        &mut self,
        _: CatalogVerificationRequest,
        _: Duration,
    ) -> Result<bool, SinkError> {
        Ok(true)
    }
    fn receive_notification(&mut self) -> Result<Option<EnablingConditionNotification>, SinkError> {
        Ok(None)
    }
}
pub struct DfmEndpoint {
    events: mpsc::Receiver<DiagnosticEvent>,
}
impl DfmTransport for DfmEndpoint {
    fn receive_event(&self) -> Result<Option<DiagnosticEvent>, SinkError> {
        Ok(self.events.try_recv().ok())
    }
    fn publish_hash_response(&self, _: bool) -> Result<(), SinkError> {
        Ok(())
    }
    fn publish_ec_notification(&self, _: EnablingConditionNotification) -> Result<(), SinkError> {
        Ok(())
    }
    fn wait(&self, timeout: Duration) -> Result<bool, SinkError> {
        std::thread::sleep(timeout);
        Ok(true)
    }
}
impl DfmProtocolTransport for DfmEndpoint {
    fn poll_catalog_requests(
        &self,
        _: &dyn Fn(&CatalogVerificationRequest) -> bool,
    ) -> Result<(), SinkError> {
        Ok(())
    }
}
pub fn endpoints() -> (ReporterEndpoint, DfmEndpoint) {
    let (events, received) = mpsc::channel();
    (
        ReporterEndpoint { events },
        DfmEndpoint { events: received },
    )
}
pub fn reporting_api(
    catalog: FaultCatalog,
    endpoint: ReporterEndpoint,
) -> Result<fault_lib::FaultApi, fault_lib::api::InitError> {
    fault_lib::FaultApi::try_new_with_transport(catalog, move || Ok(endpoint))
}
pub fn report(reporter: &mut fault_lib::reporter::Reporter) -> Result<(), SinkError> {
    use fault_lib::reporter::ReporterApi;
    let mut record = reporter.create_record(common::fault::LifecycleStage::Failed);
    record
        .env_data
        .push((
            common::types::to_static_short_string("温度").unwrap(),
            common::types::to_static_short_string("high").unwrap(),
        ))
        .unwrap();
    reporter.publish("consumer", record)
}

#[cfg(test)]
mod tests {
    #[test]
    fn neutral_public_types_and_endpoints_compile() {
        let (_reporter, dfm) = super::endpoints();
        assert!(
            common::transport::DfmTransport::receive_event(&dfm)
                .unwrap()
                .is_none()
        );
        let _: common::bounded::BoundedString<64> = common::types::ShortString::new();
    }
}

#[cfg(all(test, feature = "native-query"))]
mod query_only_tests {
    use super::*;
    use common::{
        SourceId,
        catalog::{FaultCatalogBuilder, FaultCatalogConfig},
        fault::{
            ComplianceVec, FaultDescriptor, FaultId, FaultSeverity, FaultType, IpcTimestamp,
            LifecyclePhase, LifecycleStage,
        },
        types::{MetadataVec, to_static_long_string, to_static_short_string},
    };
    use dfm_lib::{
        Iceoryx2DfmQuery, diagnostic_fault_manager::DiagnosticFaultManager,
        fault_catalog_registry::FaultCatalogRegistry, query_api::DfmQueryApi,
        query_service::native_query_service_factory, sovd_fault_storage::KvsSovdFaultStateStorage,
    };

    #[test]
    fn custom_reporting_and_native_query_share_direct_query_storage() {
        let catalog = FaultCatalogBuilder::new()
            .cfg_struct(FaultCatalogConfig {
                id: "consumer".into(),
                version: 1,
                faults: vec![FaultDescriptor {
                    id: FaultId::Numeric(42),
                    name: to_static_short_string("fault").unwrap(),
                    summary: None,
                    category: FaultType::Software,
                    severity: FaultSeverity::Error,
                    compliance: ComplianceVec::new(),
                    reporter_side_debounce: None,
                    reporter_side_reset: None,
                    manager_side_debounce: None,
                    manager_side_reset: None,
                }],
            })
            .unwrap()
            .build();
        let dir = tempfile::tempdir().unwrap();
        let storage = KvsSovdFaultStateStorage::new(dir.path(), 0).unwrap();
        let (mut reporter, endpoint) = endpoints();
        let dfm = DiagnosticFaultManager::try_with_protocol_transport(
            storage,
            FaultCatalogRegistry::new(vec![catalog]),
            None,
            Some(native_query_service_factory()),
            move || Ok(endpoint),
        )
        .unwrap();
        let direct = dfm.query_api();
        reporter
            .publish_event(&DiagnosticEvent::Fault((
                to_static_long_string("consumer").unwrap(),
                common::fault::FaultRecord {
                    id: FaultId::Numeric(42),
                    time: IpcTimestamp::default(),
                    source: SourceId {
                        entity: to_static_short_string("custom").unwrap(),
                        ecu: None,
                        domain: None,
                        sw_component: None,
                        instance: None,
                    },
                    lifecycle_phase: LifecyclePhase::Running,
                    lifecycle_stage: LifecycleStage::Failed,
                    env_data: MetadataVec::new(),
                },
            )))
            .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while direct
            .get_fault("consumer", "0x2A")
            .unwrap()
            .0
            .typed_status
            .unwrap()
            .test_failed
            != Some(true)
        {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        let native = Iceoryx2DfmQuery::new().unwrap();
        let (queried, _) = native.get_fault("consumer", "0x2A").unwrap();
        let (local, _) = direct.get_fault("consumer", "0x2A").unwrap();
        assert_eq!(queried.code, local.code);
        assert_eq!(queried.occurrence_counter, local.occurrence_counter);
        assert_eq!(queried.typed_status, local.typed_status);
        native.delete_fault("consumer", "0x2A").unwrap();
        assert_ne!(
            direct
                .get_fault("consumer", "0x2A")
                .unwrap()
                .0
                .typed_status
                .unwrap()
                .test_failed,
            Some(true)
        );
        assert_eq!(
            native.get_all_faults("consumer").unwrap().len(),
            direct.get_all_faults("consumer").unwrap().len()
        );
    }
}
