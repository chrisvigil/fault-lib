// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

#![allow(clippy::unwrap_used)]

extern crate alloc;

use alloc::sync::Arc;
use core::sync::atomic::{AtomicUsize, Ordering};
use std::{sync::Barrier, thread};

use common::{catalog::FaultCatalogBuilder, fault::FaultRecord, sink_error::SinkError};
use fault_lib::{FaultApi, FaultSinkApi, api::InitError};

struct AcceptingSink;

impl FaultSinkApi for AcceptingSink {
    fn check_fault_catalog(&self) -> Result<bool, SinkError> {
        Ok(true)
    }

    fn publish(&self, _: &str, _: FaultRecord) -> Result<(), SinkError> {
        Ok(())
    }
}

#[test]
fn concurrent_initializers_only_construct_one_sink() {
    let barrier = Barrier::new(2);
    let calls = AtomicUsize::new(0);
    let [first, second] = thread::scope(|scope| {
        let initialize = || {
            let catalog = FaultCatalogBuilder::new()
                .json_string(r#"{"id":"race","version":1,"faults":[]}"#)
                .unwrap()
                .build();
            barrier.wait();
            FaultApi::try_new_with_sink(catalog, |_, _| {
                calls.fetch_add(1, Ordering::Relaxed);
                Ok(Arc::new(AcceptingSink))
            })
        };
        let first = scope.spawn(initialize);
        let second = scope.spawn(initialize);
        [first.join().unwrap(), second.join().unwrap()]
    });
    assert!(matches!(
        (first, second),
        (Ok(_), Err(InitError::AlreadyInitialized)) | (Err(InitError::AlreadyInitialized), Ok(_))
    ));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}
