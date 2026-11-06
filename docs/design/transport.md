<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS) -->

# Reporter–DFM transport integration

## Boundary

```text
Reporter / enabling conditions
  → FaultSinkApi → bounded queue → library worker
  → ReporterTransport ⇄ DfmProtocolTransport
  → DFM dispatch → registries / FaultRecordProcessor → storage
```

Application reporting calls and fault lifecycle processing do not depend on an
adapter. Platform integration uses worker-thread factories on both sides:

```rust,ignore
let dfm = DiagnosticFaultManager::try_with_protocol_transport(
    storage, registry, cycle_provider, false,
    move || platform.create_dfm_endpoint(),
)?;
let api = FaultApi::try_new_with_transport(
    catalog,
    move || platform.create_reporter_endpoint(),
)?;
```

The reporter endpoint implements `fault_lib::transport::ReporterTransport`:

- `publish_event`: attempt a non-blocking send of a `DiagnosticEvent`;
- `verify_catalog`: verify an explicit `CatalogVerificationRequest` within the
  supplied timeout, accepting only the requesting attempt's verdict;
- `receive_notification`: non-blocking reception of one condition notification.

The DFM endpoint implements `dfm_lib::DfmProtocolTransport`, extending the existing
`DfmTransport` operations with `poll_catalog_requests`. The adapter retains its
native reply route/active-request handle, invokes the supplied read-only verifier,
and sends the correlated result only to that requester. Poll a bounded batch;
do not wait for additional requests. The verifier compares against preloaded
catalogs; this is not catalog-content upload or dynamic registration.

`DfmTransport::publish_hash_response` remains required only for source
compatibility with legacy implementations. A paired reporter never uses that
uncorrelated handshake. Adapters that do not support legacy peers should return
an error for that operation, not claim to have delivered a reply.

`FaultSinkApi` remains the higher-level reporting/test seam. Custom transports do
not implement application queueing, global singleton access or private enabling
condition manager wiring. `send_event`'s legacy no-op default on `FaultSinkApi`
does not substitute for implementing the required reporter endpoint operations.

## Thread ownership and startup

Factories run on their respective worker threads. Construct all thread-affine
backend resources inside the factory and release them on the same worker.
Endpoint methods are called on that worker; notification callbacks must not
block it. Factories must finish promptly: startup waits at most five seconds.
A factory that itself hangs cannot be forcibly terminated safely.

Reporter factory and catalog verification failures leave the singleton
uncommitted, so initialization can be retried. After a successful initialization,
the existing process-global singleton lifetime still applies; dropping the last
handle does not allow a second successful initialization in that process.

DFM's `try_with_protocol_transport` returns factory/spawn/startup errors before
exposing a manager handle. Default infallible constructors panic on startup
failure. Query-server failure retains its previous behavior: it is logged and
disables external queries rather than stopping fault reception.

## Guarantees (unchanged)

- `Reporter::publish` success means local queue acceptance, not DFM receipt,
  processing or persistence. Reporter debounce can also suppress a record and
  return success, as before.
- Queue capacity is 1024. Full queues return `SinkError::QueueFull`.
- Only faults retry after transient send errors. The retry cache holds 512
  events, evicts the oldest on overflow, and permits 10 retry attempts with
  exponential backoff (100 ms base, 5 s cap).
- Retries can reorder events; no global/per-fault ordering or duplicate
  suppression is newly promised. Adapter send success is not storage success.
- Native event/notification publishers and catalog clients explicitly discard
  rather than block on full backend buffers, even when safe overflow is disabled
  by deployment configuration. A discarded catalog attempt expires; event sends
  still do not acknowledge delivery to any particular receiver.
- Registration and condition updates remain best-effort. Registration failure
  is logged; updates change local state and notify local monitors before send.
  Equal local statuses are suppressed even after a failed send.
- No condition acknowledgement, snapshot, replay or automatic synchronization
  is introduced. Monitors remain advisory callbacks, not automatic fault gates.
- Drop waits at most two seconds for workers. Reporter retry-cache flushing is
  best-effort, not a durable queue drain. Custom endpoint operations must honor
  their non-blocking/bounded-time contracts for shutdown to remain bounded.

Future condition synchronization requires explicit protocol operations and a
compatibility decision; adapters must not silently invent stronger behavior.

## Native iceoryx2 adapter and migration

`FaultApi::try_new` and the default `DiagnosticFaultManager` constructors select
the native paired adapters. Deployment namespaces can use matching
`Iceoryx2ReporterTransport::with_service_names` and
`Iceoryx2Transport::with_service_names` factories.

| Purpose | Default service | Pattern |
|---|---|---|
| Fault/condition events | `dfm/event` | publish-subscribe |
| Catalog verification | `dfm/catalog/v2` | request-response |
| Condition notifications | `dfm/enabling_condition/notification` | publish-subscribe |
| Legacy catalog reply | `dfm/event/hash/response` | boolean broadcast |
| External query/clear | `dfm/query` | independent request-response |

Catalog requests carry attempt ID, catalog ID and digest. Native active-request
handles route results to clients; replies also echo the attempt ID. Dropping an
expired pending request prevents its response from satisfying a later attempt.
Reporters never fall back to legacy boolean broadcasts.

The updated default DFM accepts both legacy hash events and v2 requests. A new
reporter cannot initialize against an old DFM that only implements the boolean
broadcast. Upgrade DFM first, then reporters, or deploy coordinated versions.

The old `with_transport` and `run_dfm_loop` APIs intentionally retain the legacy
protocol. New integrations, including custom native-adapter factories, must use
`try_with_protocol_transport` / `run_protocol_dfm_loop` to poll v2 catalogs.

## Query/clear is separate

`DfmQueryApi` remains the consumer interface, with `DirectDfmQuery` for in-process
access and `Iceoryx2DfmQuery` for native IPC. The DFM query extension is still
concrete iceoryx2. Selecting a custom reporter transport does not select a query
transport. Use `enable_query_server = false` to avoid starting that service.

## Follow-up dependency isolation

This milestone adds a supported protocol seam, not a fully middleware-free
dependency graph. `common` still owns bounded iceoryx2 containers, service names,
wire DTOs and `ZeroCopySend` derives. Neither endpoint trait requires middleware
resource types or `ZeroCopySend` bounds, but payload types retain these existing
constraints. Cargo and Bazel still include native dependencies.

A separately reviewed migration will separate domain/protocol types from wire
DTOs and allow single-backend builds, with query transport gated independently.
S-CORE communication and uProtocol-over-iceoryx2 can implement these same endpoint
semantics; neither is mandatory or implemented here. A uProtocol adapter needs
its own schema/addressing mapping and is not wire-compatible with native events
merely because both use iceoryx2 underneath.
