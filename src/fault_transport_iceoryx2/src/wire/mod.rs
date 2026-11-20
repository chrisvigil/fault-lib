// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)
//! Native-only DTOs. No domain struct is embedded in a wire payload.
mod catalog;
mod enabling_condition;
mod fault;
#[cfg(feature = "query")]
pub mod query;
mod types;

pub use catalog::*;
pub use enabling_condition::*;
pub use fault::*;
pub use types::*;
