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
    storage, registry, cycle_provider, None,
    move || platform.create_dfm_endpoint(),
)?;
let api = FaultApi::try_new_with_transport(
    catalog,
    move || platform.create_reporter_endpoint(),
)?;
```

The reporter endpoint implements `common::transport::ReporterTransport`
(also re-exported at `fault_lib::transport::ReporterTransport`):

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

With default features, `FaultApi::try_new` and the native
`DiagnosticFaultManager` constructors select the native paired adapters.
Implementations, DTOs, service names and raw query I/O live in
`fault_transport_iceoryx2`, which depends on `common`, never on either facade.
Deployment namespaces can use matching
`Iceoryx2ReporterTransport::with_service_names` and
`Iceoryx2Transport::with_service_names` factories.

| Purpose | Default service | Pattern |
|---|---|---|
| Fault/condition events | `dfm/native/v3/event` | publish-subscribe |
| Catalog verification | `dfm/native/v3/catalog` | request-response |
| Condition notifications | `dfm/native/v3/enabling_condition/notification` | publish-subscribe |
| Legacy hash operation | `dfm/native/v3/event/hash/response` | boolean broadcast |
| External query/clear | `dfm/native/v3/query` | independent request-response |

Catalog requests carry attempt ID, catalog ID and digest. Native active-request
handles route results to clients; replies also echo the attempt ID. Dropping an
expired pending request prevents its response from satisfying a later attempt.
Reporters never fall back to legacy boolean broadcasts.

Native payload identities have changed. Deploy coordinated reporter/DFM upgrades
and upgrade native query clients too. Old native names and layouts are not
compatible; there is no fallback or dual-stack compatibility claim. Equal layout
sizes alone would not establish iceoryx2 type compatibility. Catalog JSON/digests
and persistence keys are unchanged.

The old `with_transport` and `run_dfm_loop` APIs intentionally retain the legacy
protocol. New integrations, including custom native-adapter factories, must use
`try_with_protocol_transport` / `run_protocol_dfm_loop` to poll catalog requests.

## Query/clear is separate

`DfmQueryApi`, `DirectDfmQuery` and `query_api()` are always available.
`DfmQueryService` is a worker-owned, transport-neutral polling service.
Platform constructors take `Option<QueryServiceFactory<S>>`, not a bool.
The factory receives a `SovdFaultManager` sharing the processor's storage and
registry; its result is used and dropped on the worker and need not be `Send`.
`None` disables external query I/O, not direct queries.

With `dfm_lib/iceoryx2-query`, use
`Some(query_service::native_query_service_factory())` with **any** reporting
transport. `Iceoryx2DfmQuery` implements the remote client API. Query conversion
remains intentionally lossy: 64/128-byte text fields, eight metadata pairs,
64 faults per response, and omitted SOVD fields. Reporting conversion never
truncates and rejects malformed UTF-8 as a permanent `BadDescriptor` error.

## Build-time dependency isolation

`common` is always middleware-free. Its bounded strings/vectors use private safe
arrayvec storage, with byte/element limits preserved. The endpoint traits have one
owner, `common::transport`; both facades re-export them.

- `fault_lib`: default `iceoryx2`; disable defaults for custom reporting.
- `dfm_lib`: default `iceoryx2-reporting` and `iceoryx2-query`, independently selectable.
- Adapter: no defaults; independent `reporter`, `dfm`, `query` features.
- Bazel: `fault_lib_core`, `dfm_lib_core`, `dfm_lib_reporting_native`,
  `dfm_lib_query_native` and matching adapter targets have real dependency lists.

The standalone consumer and graph tests prove native-free builds without relying
on workspace feature unification. See the [transport migration guide](transport-migration.md).
S-CORE and uProtocol implementations, runtime multi-backend selection and stronger
delivery guarantees remain out of scope.
