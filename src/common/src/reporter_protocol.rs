// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)

//! Catalog verification for the paired reporter/DFM protocol.
//!
//! Requests verify preloaded catalogs; they do not register catalog contents.
//! These bounded DTOs retain the current iceoryx2 wire constraints. Separating
//! domain types from adapter wire representations is a follow-up migration.

use iceoryx2::prelude::ZeroCopySend;

use crate::types::{LongString, Sha256Vec};

/// A verification attempt. Correlation is scoped to the requesting endpoint;
/// adapters must additionally route responses to the original requester.
#[derive(Debug, Clone, ZeroCopySend)]
#[repr(C)]
pub struct CatalogVerificationRequest {
    /// Attempt identifier scoped to the requesting endpoint.
    pub request_id: u64,
    /// Identifier of the catalog already loaded by the DFM.
    pub catalog_id: LongString,
    /// SHA-256 digest of the reporter's catalog.
    pub hash: Sha256Vec,
}

/// Verdict for exactly one verification attempt.
#[derive(Debug, Clone, Copy, ZeroCopySend)]
#[repr(C)]
pub struct CatalogVerificationResponse {
    /// Echo of the request's attempt identifier.
    pub request_id: u64,
    /// Whether the preloaded catalog exists and has the same digest.
    pub matches: bool,
}
