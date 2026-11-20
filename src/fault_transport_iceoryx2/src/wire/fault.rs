// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)
use super::{WireMetadataVec, WireShortString};
use iceoryx2::prelude::ZeroCopySend;

#[derive(Debug, Clone, ZeroCopySend)]
#[repr(C)]
pub enum WireFaultId {
    Numeric(u32),
    Text(WireShortString),
    Uuid([u8; 16]),
}

#[derive(Debug, Clone, Copy, ZeroCopySend)]
#[repr(C)]
pub enum WireLifecyclePhase {
    Init,
    Running,
    Suspend,
    Resume,
    Shutdown,
}

#[derive(Debug, Clone, Copy, ZeroCopySend)]
#[repr(C)]
pub enum WireLifecycleStage {
    NotTested,
    PreFailed,
    Failed,
    PrePassed,
    Passed,
}

#[derive(Debug, Clone, Copy, ZeroCopySend)]
#[repr(C)]
pub struct WireTimestamp {
    pub seconds_since_epoch: u64,
    pub nanoseconds: u32,
}

#[derive(Debug, Clone, ZeroCopySend)]
#[repr(C)]
pub struct WireSourceId {
    pub entity: WireShortString,
    pub ecu: Option<WireShortString>,
    pub domain: Option<WireShortString>,
    pub sw_component: Option<WireShortString>,
    pub instance: Option<WireShortString>,
}

#[derive(Debug, Clone, ZeroCopySend)]
#[repr(C)]
pub struct WireFaultRecord {
    pub id: WireFaultId,
    pub time: WireTimestamp,
    pub source: WireSourceId,
    pub lifecycle_phase: WireLifecyclePhase,
    pub lifecycle_stage: WireLifecycleStage,
    pub env_data: WireMetadataVec,
}
