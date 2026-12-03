<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS) -->

# Transport migration guide

This guide covers the move to middleware-neutral core types and configurable
transport endpoints. The change breaks Rust source and native iceoryx2 wire
compatibility. Upgrade native reporter, DFM and query-client deployments
together. Catalogs and stored fault data need no migration.

## Bounded domain values

The existing names now resolve to middleware-neutral wrappers:

| Alias | New type |
|---|---|
| `ShortString` | `BoundedString<64>` |
| `LongString` | `BoundedString<128>` |
| `MetadataVec` | `BoundedVec<(ShortString, ShortString), 8>` |
| `ComplianceVec` | `BoundedVec<ComplianceTag, 8>` |
| `Sha256Vec` | `BoundedVec<u8, 32>` |

String capacities count UTF-8 **bytes**, not characters. Valid Unicode is now
accepted; the old native `StaticString` restricted input to nonzero ASCII.
Construction never truncates; rejected growth leaves content unchanged. JSON is
still strings/sequences, and oversized deserialization fails.

```rust
use common::{
    bounded::{BoundedStringError, CapacityError},
    types::{MetadataVec, ShortString, to_static_short_string},
};

let key: ShortString = to_static_short_string("温度")?;
let value = ShortString::try_from("high")?;
let mut metadata = MetadataVec::new();
metadata.push((key, value))?;
for (key, value) in &metadata {
    println!("{}={}", key.as_str(), value.as_str());
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

The helper names `to_static_short_string` / `to_static_long_string` remain, but
return `BoundedStringError::{InvalidUtf8, Capacity(CapacityError)}`.
Vector construction/push returns `CapacityError { capacity, attempted }`.
Replace `from_bytes` with `try_from`, use `as_slice()` for slice methods, and
remove native container trait imports. There is no compatibility container API
and no neutral truncation constructor. Descriptor macros reject more than eight
compliance tags at compile time.

`IpcTimestamp` and `IpcDuration` keep their names and logical fields but no longer
promise native layout or implement `ZeroCopySend`.

## Endpoint and wire ownership

The three endpoint traits live in `common::transport`. Existing facade trait
paths re-export the same definitions. Native-only
`common::{ipc_service_name, ipc_service_type, query_protocol}` are removed.

Use adapter imports for explicit native factories:

```rust,ignore
use fault_transport_iceoryx2::{Iceoryx2ReporterTransport, Iceoryx2Transport};
use fault_transport_iceoryx2::{service_names, wire};
```

The adapter has no default features: request `reporter`, `dfm` and/or `query`
as needed. Its wire DTOs own their nested representations; logical domain types
are not shared-memory layouts. Reporting codecs preserve bounded payloads and
map invalid text/capacity errors to permanent `SinkError::BadDescriptor`.
Native query conversion alone retains its documented lossy bounds and omitted
fields, including the 64-fault response limit (no pagination added).

All native names moved to `dfm/native/v3/*`; see the
[service table](transport.md#native-iceoryx2-adapter-and-migration).
There is no old-service fallback, DFM-first interoperability promise, or claim
that equal `repr(C)` sizes establish compatibility.

## DFM type annotations and query factories

`DiagnosticFaultManager<S, T>` no longer has a default `T`. Constructor calls
still infer their transport. Explicit type annotations must include it:

```rust,ignore
let dfm: DiagnosticFaultManager<MyStorage, MyDfmEndpoint> =
    DiagnosticFaultManager::try_with_protocol_transport(
        storage, registry, cycle_provider,
        None, // replaces the former false query-server argument
        move || platform.create_dfm_endpoint(),
    )?;
```

Replace the former `true` argument with
`Some(query_service::native_query_service_factory())`, enabled by
`dfm_lib/iceoryx2-query`. Custom services implement `DfmQueryService::poll`:

```rust,ignore
let query_factory: QueryServiceFactory<MyStorage> = Box::new(|manager| {
    // manager shares the DFM processor's storage and registry.
    Ok(Box::new(MyQueryService::new(manager)?))
});
let dfm = DiagnosticFaultManager::try_with_protocol_transport(
    storage, registry, None, Some(query_factory),
    move || platform.create_dfm_endpoint(),
)?;
```

The factory is `Send`, but runs on the DFM worker; services need not be `Send`.
Creation, polling and drop stay on that worker. Startup/poll failures are logged
without disabling reporting. `None` leaves `DfmQueryApi`, `DirectDfmQuery` and
`query_api()` available.

## Selecting a build

```toml
[dependencies]
common = { path = "path/to/src/common" }
fault_lib = { path = "path/to/src/fault_lib", default-features = false }
dfm_lib = { path = "path/to/src/dfm_lib", default-features = false }
# For native query with custom reporting, add features = ["iceoryx2-query"]
# to dfm_lib. Do not enable iceoryx2-reporting for that configuration.
```

Without defaults, native convenience constructors/exports are absent, not stubs.
Use `FaultApi::try_new_with_transport` and the DFM platform constructors.
Default `fault_lib` enables `iceoryx2` (adapter `reporter`); default `dfm_lib`
enables independent `iceoryx2-reporting` (adapter `dfm`) and `iceoryx2-query`.
Default `FaultApi::{new, try_new}` and DFM native convenience calls remain valid.
Native `with_query_server` requires both DFM features.

```sh
cargo check --locked --manifest-path tests/fixtures/custom_transport/Cargo.toml --all-targets
python3 tools/check_transport_dependencies.py
cargo test --locked --manifest-path tests/fixtures/custom_transport/Cargo.toml --features native-query
cargo test --locked -p dfm_lib --no-default-features --all-targets
cargo test --locked -p dfm_lib --no-default-features --features iceoryx2-query --all-targets
bazel test //tests/transport_matrix/...
```

Bazel consumers choose `//src/fault_lib:fault_lib_core` and
`//src/dfm_lib:dfm_lib_core`, or DFM `:dfm_lib_reporting_native` /
`:dfm_lib_query_native`. The original facade labels retain native defaults.
Adapter labels `:reporter`, `:dfm`, `:query` select only their endpoint modules.
Graph checks inspect resolved Rust-library dependencies, not filenames or a
workspace build with unified features.

## What did not change

`Reporter::{new, create_record, publish}`, catalog/config fields, condition APIs
and lifecycle processing retain their reporting signatures and meaning.
Catalog canonical JSON/digests and persisted fault keys are unchanged.

Success still means local enqueue acceptance, **not** DFM receipt/persistence;
debounce may suppress a publish. Limits remain 1024 queue slots, 512 retry entries,
10 retries, 100 ms base / 5 s capped backoff, 500 ms catalog verification and 2 s
drop joins. Conditions remain best-effort, local-before-remote and advisory,
without acknowledgement, replay, synchronization or automatic gating.

S-CORE/uProtocol adapters, runtime multi-transport selection and stronger delivery
guarantees are not implemented.
