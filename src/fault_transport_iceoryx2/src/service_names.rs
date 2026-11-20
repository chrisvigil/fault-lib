// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)
//! Versioned native service identity. New DTOs never share old native channels.
pub type ServiceType = iceoryx2::service::ipc_threadsafe::Service;
pub const DIAGNOSTIC_FAULT_MANAGER_EVENT_SERVICE_NAME: &str = "dfm/native/v3/event";
pub const DIAGNOSTIC_FAULT_MANAGER_HASH_CHECK_RESPONSE_SERVICE_NAME: &str =
    "dfm/native/v3/event/hash/response";
pub const ENABLING_CONDITION_NOTIFICATION_SERVICE_NAME: &str =
    "dfm/native/v3/enabling_condition/notification";
pub const DFM_CATALOG_SERVICE_NAME: &str = "dfm/native/v3/catalog";
pub const DFM_QUERY_SERVICE_NAME: &str = "dfm/native/v3/query";
