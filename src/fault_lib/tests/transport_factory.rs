// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

//! External-consumer contract: failed startup is retryable and factories run on workers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use common::{
    enabling_condition::EnablingConditionNotification,
    reporter_protocol::CatalogVerificationRequest, sink_error::SinkError, types::DiagnosticEvent,
};
use core::time::Duration;
use fault_lib::{FaultApi, transport::ReporterTransport};

struct Endpoint {
    verdict: Result<bool, SinkError>,
}

impl ReporterTransport for Endpoint {
    fn publish_event(&mut self, _: &DiagnosticEvent) -> Result<(), SinkError> {
        Err(SinkError::TransportDown)
    }

    fn verify_catalog(
        &mut self,
        request: CatalogVerificationRequest,
        _: Duration,
    ) -> Result<bool, SinkError> {
        assert_eq!(request.catalog_id.to_string(), "hvac");
        self.verdict.clone()
    }

    fn receive_notification(&mut self) -> Result<Option<EnablingConditionNotification>, SinkError> {
        Ok(None)
    }
}

fn catalog() -> fault_lib::catalog::FaultCatalog {
    fault_lib::catalog::FaultCatalogBuilder::new()
        .json_string(include_str!("data/hvac_fault_catalog.json"))
        .unwrap()
        .build()
}

#[test]
fn custom_factory_failure_and_handshake_failure_do_not_commit_singleton() {
    let parent = std::thread::current().id();
    let factory_error = FaultApi::try_new_with_transport(catalog(), move || {
        assert_ne!(std::thread::current().id(), parent);
        Err::<Endpoint, _>(SinkError::TransportDown)
    });
    assert!(factory_error.is_err());
    assert!(FaultApi::try_get_fault_catalog().is_none());

    for verdict in [Ok(false), Err(SinkError::Timeout)] {
        assert!(
            FaultApi::try_new_with_transport(catalog(), move || Ok(Endpoint { verdict })).is_err()
        );
        assert!(FaultApi::try_get_fault_catalog().is_none());
    }

    let api = FaultApi::try_new_with_transport(catalog(), move || {
        assert_ne!(std::thread::current().id(), parent);
        Ok(Endpoint { verdict: Ok(true) })
    })
    .unwrap();
    assert!(FaultApi::try_get_fault_catalog().is_some());
    drop(api);
}
