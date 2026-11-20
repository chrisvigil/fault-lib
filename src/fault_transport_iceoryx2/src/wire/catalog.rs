// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)
use super::{WireLongString, WireSha256Vec};
use iceoryx2::prelude::ZeroCopySend;

#[derive(Debug, Clone, ZeroCopySend)]
#[repr(C)]
pub struct WireCatalogVerificationRequest {
    pub request_id: u64,
    pub catalog_id: WireLongString,
    pub hash: WireSha256Vec,
}

#[derive(Debug, Clone, Copy, ZeroCopySend)]
#[repr(C)]
pub struct WireCatalogVerificationResponse {
    pub request_id: u64,
    pub matches: bool,
}
