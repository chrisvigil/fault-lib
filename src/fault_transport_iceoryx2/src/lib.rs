// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

//! Native wire schema and adapters for the reporter–DFM protocol.
extern crate alloc;
pub mod codec;
#[cfg(feature = "query")]
pub mod query;
#[cfg(feature = "reporter")]
mod reporter;
pub mod service_names;
pub mod wire;
#[cfg(feature = "reporter")]
pub use reporter::Iceoryx2ReporterTransport;
#[cfg(feature = "dfm")]
mod dfm;
#[cfg(feature = "dfm")]
pub use dfm::{Iceoryx2Transport, TransportInitError};

#[cfg(all(test, any(feature = "reporter", feature = "dfm")))]
fn unique_ipc_service_name(prefix: &str) -> alloc::string::String {
    static NEXT: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
    alloc::format!(
        "test/native/{prefix}/{}/{}",
        std::process::id(),
        NEXT.fetch_add(1, core::sync::atomic::Ordering::Relaxed)
    )
}
