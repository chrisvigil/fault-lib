// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)
use super::WireShortString;
use iceoryx2::prelude::ZeroCopySend;

#[derive(Debug, Clone, Copy, ZeroCopySend)]
#[repr(C)]
pub enum WireEnablingConditionStatus {
    Active,
    Inactive,
}

#[derive(Debug, Clone, ZeroCopySend)]
#[repr(C)]
pub struct WireEnablingConditionNotification {
    pub id: WireShortString,
    pub status: WireEnablingConditionStatus,
}
