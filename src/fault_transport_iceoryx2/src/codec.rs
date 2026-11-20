// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)
//! Explicit, lossless reporting conversion. Wire layouts never define domain layouts.
use crate::wire::{
    WireCatalogVerificationRequest, WireCatalogVerificationResponse, WireDiagnosticEvent,
    WireEnablingConditionNotification, WireEnablingConditionStatus, WireFaultId, WireFaultRecord,
    WireLifecyclePhase, WireLifecycleStage, WireLongString, WireMetadataVec, WireSha256Vec,
    WireShortString, WireSourceId, WireTimestamp,
};
use common::{
    SourceId,
    enabling_condition::{EnablingConditionNotification, EnablingConditionStatus},
    fault::{FaultId, FaultRecord, IpcTimestamp, LifecyclePhase, LifecycleStage},
    reporter_protocol::{CatalogVerificationRequest, CatalogVerificationResponse},
    sink_error::SinkError,
    types::{DiagnosticEvent, LongString, MetadataVec, Sha256Vec, ShortString},
};
use iceoryx2_bb_container::{string::String as _, vector::Vector as _};

/// Permanent payload conversion errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CodecError {
    #[error("wire string is not valid UTF-8")]
    InvalidUtf8,
    #[error("wire/domain capacity exceeded")]
    Capacity,
}

impl From<CodecError> for SinkError {
    fn from(value: CodecError) -> Self {
        Self::BadDescriptor(format!("native codec: {value}").into())
    }
}

fn encode_short(value: &ShortString) -> Result<WireShortString, CodecError> {
    WireShortString::try_from(value.as_bytes()).map_err(|_| CodecError::Capacity)
}
fn encode_long(value: &LongString) -> Result<WireLongString, CodecError> {
    WireLongString::try_from(value.as_bytes()).map_err(|_| CodecError::Capacity)
}
fn decode_short(value: &WireShortString) -> Result<ShortString, CodecError> {
    let text = core::str::from_utf8(value.as_bytes()).map_err(|_| CodecError::InvalidUtf8)?;
    ShortString::try_from(text.as_bytes()).map_err(|_| CodecError::Capacity)
}
fn decode_long(value: &WireLongString) -> Result<LongString, CodecError> {
    let text = core::str::from_utf8(value.as_bytes()).map_err(|_| CodecError::InvalidUtf8)?;
    LongString::try_from(text.as_bytes()).map_err(|_| CodecError::Capacity)
}

macro_rules! mapped_enum {
    ($encode:ident, $decode:ident, $domain:ident, $wire:ident, $($variant:ident),+ $(,)?) => {
        fn $encode(value: $domain) -> $wire {
            match value { $($domain::$variant => $wire::$variant),+ }
        }
        fn $decode(value: $wire) -> $domain {
            match value { $($wire::$variant => $domain::$variant),+ }
        }
    };
}
mapped_enum!(
    encode_phase,
    decode_phase,
    LifecyclePhase,
    WireLifecyclePhase,
    Init,
    Running,
    Suspend,
    Resume,
    Shutdown
);
mapped_enum!(
    encode_stage,
    decode_stage,
    LifecycleStage,
    WireLifecycleStage,
    NotTested,
    PreFailed,
    Failed,
    PrePassed,
    Passed
);
mapped_enum!(
    encode_status,
    decode_status,
    EnablingConditionStatus,
    WireEnablingConditionStatus,
    Active,
    Inactive
);

fn encode_id(value: &FaultId) -> Result<WireFaultId, CodecError> {
    Ok(match value {
        FaultId::Numeric(id) => WireFaultId::Numeric(*id),
        FaultId::Text(text) => WireFaultId::Text(encode_short(text)?),
        FaultId::Uuid(id) => WireFaultId::Uuid(*id),
    })
}
fn decode_id(value: &WireFaultId) -> Result<FaultId, CodecError> {
    Ok(match value {
        WireFaultId::Numeric(id) => FaultId::Numeric(*id),
        WireFaultId::Text(text) => FaultId::Text(decode_short(text)?),
        WireFaultId::Uuid(id) => FaultId::Uuid(*id),
    })
}
fn encode_record(value: &FaultRecord) -> Result<WireFaultRecord, CodecError> {
    let mut env_data = WireMetadataVec::new();
    for (key, value) in value.env_data.iter() {
        env_data
            .push((encode_short(key)?, encode_short(value)?))
            .map_err(|_| CodecError::Capacity)?;
    }
    Ok(WireFaultRecord {
        id: encode_id(&value.id)?,
        time: WireTimestamp {
            seconds_since_epoch: value.time.seconds_since_epoch,
            nanoseconds: value.time.nanoseconds,
        },
        source: WireSourceId {
            entity: encode_short(&value.source.entity)?,
            ecu: value.source.ecu.as_ref().map(encode_short).transpose()?,
            domain: value.source.domain.as_ref().map(encode_short).transpose()?,
            sw_component: value
                .source
                .sw_component
                .as_ref()
                .map(encode_short)
                .transpose()?,
            instance: value
                .source
                .instance
                .as_ref()
                .map(encode_short)
                .transpose()?,
        },
        lifecycle_phase: encode_phase(value.lifecycle_phase),
        lifecycle_stage: encode_stage(value.lifecycle_stage),
        env_data,
    })
}
fn decode_record(value: &WireFaultRecord) -> Result<FaultRecord, CodecError> {
    let mut env_data = MetadataVec::new();
    for (key, value) in value.env_data.iter() {
        env_data
            .push((decode_short(key)?, decode_short(value)?))
            .map_err(|_| CodecError::Capacity)?;
    }
    Ok(FaultRecord {
        id: decode_id(&value.id)?,
        time: IpcTimestamp {
            seconds_since_epoch: value.time.seconds_since_epoch,
            nanoseconds: value.time.nanoseconds,
        },
        source: SourceId {
            entity: decode_short(&value.source.entity)?,
            ecu: value.source.ecu.as_ref().map(decode_short).transpose()?,
            domain: value.source.domain.as_ref().map(decode_short).transpose()?,
            sw_component: value
                .source
                .sw_component
                .as_ref()
                .map(decode_short)
                .transpose()?,
            instance: value
                .source
                .instance
                .as_ref()
                .map(decode_short)
                .transpose()?,
        },
        lifecycle_phase: decode_phase(value.lifecycle_phase),
        lifecycle_stage: decode_stage(value.lifecycle_stage),
        env_data,
    })
}

/// Encode a logical event without truncation.
///
/// # Errors
/// Returns a permanent conversion error on invalid bounded data.
pub fn encode_event(value: &DiagnosticEvent) -> Result<WireDiagnosticEvent, CodecError> {
    Ok(match value {
        DiagnosticEvent::Hash((path, hash)) => WireDiagnosticEvent::Hash((
            encode_long(path)?,
            WireSha256Vec::try_from(hash.as_slice()).map_err(|_| CodecError::Capacity)?,
        )),
        DiagnosticEvent::Fault((path, record)) => {
            WireDiagnosticEvent::Fault((encode_long(path)?, encode_record(record)?))
        }
        DiagnosticEvent::EnablingConditionRegister(id) => {
            WireDiagnosticEvent::EnablingConditionRegister(encode_short(id)?)
        }
        DiagnosticEvent::EnablingConditionStatusChange((id, status)) => {
            WireDiagnosticEvent::EnablingConditionStatusChange((
                encode_short(id)?,
                encode_status(*status),
            ))
        }
    })
}
/// Decode a native event, validating UTF-8 at the boundary.
///
/// # Errors
/// Returns a permanent conversion error; no lossy replacement is performed.
pub fn decode_event(value: &WireDiagnosticEvent) -> Result<DiagnosticEvent, CodecError> {
    Ok(match value {
        WireDiagnosticEvent::Hash((path, hash)) => DiagnosticEvent::Hash((
            decode_long(path)?,
            Sha256Vec::try_from(hash.as_slice()).map_err(|_| CodecError::Capacity)?,
        )),
        WireDiagnosticEvent::Fault((path, record)) => {
            DiagnosticEvent::Fault((decode_long(path)?, decode_record(record)?))
        }
        WireDiagnosticEvent::EnablingConditionRegister(id) => {
            DiagnosticEvent::EnablingConditionRegister(decode_short(id)?)
        }
        WireDiagnosticEvent::EnablingConditionStatusChange((id, status)) => {
            DiagnosticEvent::EnablingConditionStatusChange((
                decode_short(id)?,
                decode_status(*status),
            ))
        }
    })
}
/// Encode an explicit catalog attempt.
///
/// # Errors
/// Returns a conversion error if bounded values cannot be represented.
pub fn encode_catalog_request(
    value: &CatalogVerificationRequest,
) -> Result<WireCatalogVerificationRequest, CodecError> {
    Ok(WireCatalogVerificationRequest {
        request_id: value.request_id,
        catalog_id: encode_long(&value.catalog_id)?,
        hash: WireSha256Vec::try_from(value.hash.as_slice()).map_err(|_| CodecError::Capacity)?,
    })
}
/// Decode an explicit catalog attempt.
///
/// # Errors
/// Returns a conversion error for invalid text/capacity.
pub fn decode_catalog_request(
    value: &WireCatalogVerificationRequest,
) -> Result<CatalogVerificationRequest, CodecError> {
    Ok(CatalogVerificationRequest {
        request_id: value.request_id,
        catalog_id: decode_long(&value.catalog_id)?,
        hash: Sha256Vec::try_from(value.hash.as_slice()).map_err(|_| CodecError::Capacity)?,
    })
}
/// Encode a correlated catalog verdict.
///
/// # Errors
/// This scalar-only conversion cannot currently fail.
pub fn encode_catalog_response(
    value: &CatalogVerificationResponse,
) -> Result<WireCatalogVerificationResponse, CodecError> {
    Ok(WireCatalogVerificationResponse {
        request_id: value.request_id,
        matches: value.matches,
    })
}
/// Decode a correlated catalog verdict.
///
/// # Errors
/// This scalar-only conversion cannot currently fail.
pub fn decode_catalog_response(
    value: &WireCatalogVerificationResponse,
) -> Result<CatalogVerificationResponse, CodecError> {
    Ok(CatalogVerificationResponse {
        request_id: value.request_id,
        matches: value.matches,
    })
}
/// Encode a condition notification.
///
/// # Errors
/// Returns a conversion error if its identifier cannot be represented.
pub fn encode_notification(
    value: &EnablingConditionNotification,
) -> Result<WireEnablingConditionNotification, CodecError> {
    Ok(WireEnablingConditionNotification {
        id: encode_short(&value.id)?,
        status: encode_status(value.status),
    })
}
/// Decode a condition notification.
///
/// # Errors
/// Returns a conversion error for invalid identifier text.
pub fn decode_notification(
    value: &WireEnablingConditionNotification,
) -> Result<EnablingConditionNotification, CodecError> {
    Ok(EnablingConditionNotification {
        id: decode_short(&value.id)?,
        status: decode_status(value.status),
    })
}
