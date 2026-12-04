// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

#![allow(clippy::unwrap_used)]

extern crate alloc;

use alloc::sync::Arc;
use std::sync::Mutex;

use common::{
    catalog::FaultCatalogBuilder,
    enabling_condition::{EnablingConditionNotification, EnablingConditionStatus},
    fault::FaultRecord,
    sink_error::SinkError,
    types::{DiagnosticEvent, to_static_short_string},
};
use fault_lib::{FaultApi, FaultSinkApi, api::InitError};

struct TestSink(Result<bool, SinkError>);

impl FaultSinkApi for TestSink {
    fn check_fault_catalog(&self) -> Result<bool, SinkError> {
        self.0.clone()
    }

    fn publish(&self, _: &str, _: FaultRecord) -> Result<(), SinkError> {
        Ok(())
    }

    fn send_event(&self, _: DiagnosticEvent) -> Result<(), SinkError> {
        panic!("received notification must not go back to the transport");
    }
}

#[test]
fn failed_initialization_can_retry_and_only_current_notifications_are_delivered() {
    let catalog = || {
        FaultCatalogBuilder::new()
            .json_string(r#"{"id":"hvac","version":1,"faults":[]}"#)
            .unwrap()
            .build()
    };
    let mut stale_notifications = None;
    let result = FaultApi::try_new_with_sink(catalog(), |candidate, notifications| {
        assert_eq!(candidate.id, "hvac");
        assert_eq!(candidate.config_hash(), catalog().config_hash());
        assert!(FaultApi::try_get_fault_catalog().is_none());
        stale_notifications = Some(notifications);
        Err(SinkError::TransportDown)
    });
    assert!(matches!(
        result,
        Err(InitError::CustomSinkInit(SinkError::TransportDown))
    ));
    assert!(FaultApi::try_get_fault_catalog().is_none());

    let result = FaultApi::try_new_with_sink(catalog(), |_, _| Ok(Arc::new(TestSink(Ok(false)))));
    assert!(matches!(result, Err(InitError::CatalogVerification(_))));
    assert!(FaultApi::try_get_fault_catalog().is_none());
    let result = FaultApi::try_new_with_sink(catalog(), |_, _| {
        Ok(Arc::new(TestSink(Err(SinkError::Timeout))))
    });
    assert!(matches!(
        result,
        Err(InitError::CatalogVerification(SinkError::Timeout))
    ));
    assert!(FaultApi::try_get_fault_catalog().is_none());

    let mut notifications = None;
    let _api = FaultApi::try_new_with_sink(catalog(), |_, handle| {
        notifications = Some(handle);
        Ok(Arc::new(TestSink(Ok(true))))
    })
    .unwrap();
    let notifications = notifications.unwrap();
    let statuses = Arc::new(Mutex::new(Vec::new()));
    let observed = Arc::clone(&statuses);
    let monitor = FaultApi::create_fault_monitor(&["remote"], move |_: &str, status| {
        observed.lock().unwrap().push(status);
    })
    .unwrap();
    let notification = EnablingConditionNotification {
        id: to_static_short_string("remote").unwrap(),
        status: EnablingConditionStatus::Active,
    };
    stale_notifications.unwrap().notify(&notification);
    assert_eq!(FaultApi::get_enabling_condition_status("remote"), None);
    notifications.notify(&notification);
    notifications.notify(&notification);
    assert_eq!(*statuses.lock().unwrap(), [EnablingConditionStatus::Active]);
    drop(monitor);
    notifications.notify(&EnablingConditionNotification {
        status: EnablingConditionStatus::Inactive,
        ..notification
    });
    assert_eq!(*statuses.lock().unwrap(), [EnablingConditionStatus::Active]);
}
