// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)
#![allow(clippy::unwrap_used)]
extern crate alloc;

use alloc::sync::Arc;
use common::{
    reporter_protocol::CatalogVerificationRequest,
    sink_error::SinkError,
    transport::{DfmProtocolTransport, ReporterTransport},
    types::{Sha256Vec, to_static_long_string},
};
use core::time::Duration;
use fault_transport_iceoryx2::{Iceoryx2ReporterTransport, Iceoryx2Transport};
use std::sync::mpsc;

#[test]
#[serial_test::serial(ipc)]
fn native_catalog_verdicts_are_routed_and_old_replies_cannot_satisfy_new_requests() {
    let prefix = format!("test/paired/{}", std::process::id());
    let event = format!("{prefix}/event");
    let catalog_service = format!("{prefix}/catalog");
    let notification = format!("{prefix}/notification");
    let (ready, started) = mpsc::sync_channel(1);
    let (stop, stopped) = mpsc::channel();
    let names = (event.clone(), catalog_service.clone(), notification.clone());
    let server = std::thread::spawn(move || {
        let transport =
            Iceoryx2Transport::with_service_names(&names.0, &names.1, &names.2).unwrap();
        ready.send(()).unwrap();
        while stopped.try_recv().is_err() {
            transport
                .poll_catalog_requests(&|request| {
                    if request.request_id == 2 {
                        std::thread::sleep(Duration::from_millis(40));
                    }
                    request.catalog_id.as_str() == "known"
                })
                .unwrap();
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    started.recv_timeout(Duration::from_secs(2)).unwrap();
    let barrier = Arc::new(std::sync::Barrier::new(2));
    let mut clients = Vec::new();
    for (id, expected) in [("known", true), ("unknown", false)] {
        let names = (event.clone(), catalog_service.clone(), notification.clone());
        let barrier = Arc::clone(&barrier);
        clients.push(std::thread::spawn(move || {
            let mut endpoint =
                Iceoryx2ReporterTransport::with_service_names(&names.0, &names.1, &names.2)
                    .unwrap();
            barrier.wait();
            // Same attempt ID across clients must not cross-route verdicts.
            let request = CatalogVerificationRequest {
                request_id: 1,
                catalog_id: to_static_long_string(id).unwrap(),
                hash: Sha256Vec::default(),
            };
            assert_eq!(
                endpoint
                    .verify_catalog(request, Duration::from_secs(1))
                    .unwrap(),
                expected
            );
        }));
    }
    for client in clients {
        client.join().unwrap();
    }
    let mut endpoint =
        Iceoryx2ReporterTransport::with_service_names(&event, &catalog_service, &notification)
            .unwrap();
    let request = CatalogVerificationRequest {
        request_id: 2,
        catalog_id: to_static_long_string("known").unwrap(),
        hash: Sha256Vec::default(),
    };
    assert_eq!(
        endpoint.verify_catalog(request, Duration::from_millis(10)),
        Err(SinkError::Timeout)
    );
    // The delayed positive reply to request 2 must not satisfy request 3.
    let request = CatalogVerificationRequest {
        request_id: 3,
        catalog_id: to_static_long_string("unknown").unwrap(),
        hash: Sha256Vec::default(),
    };
    assert!(
        !endpoint
            .verify_catalog(request, Duration::from_secs(1))
            .unwrap()
    );
    stop.send(()).unwrap();
    server.join().unwrap();
}
