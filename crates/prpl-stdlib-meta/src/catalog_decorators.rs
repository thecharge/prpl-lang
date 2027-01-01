//! Canonical PRPL `@decorator` metadata across Levels 1–3.

use crate::catalog::DecoratorSpec;

/// Canonical decorators across PRPL Levels 1–3.
pub const CANONICAL_DECORATORS: &[DecoratorSpec] = &[
    DecoratorSpec {
        name: "doc",
        level: 1,
        doc: "@doc(\"language/chapter\") — bind test to generated documentation",
    },
    DecoratorSpec {
        name: "unit",
        level: 1,
        doc: "@unit — pure unit test tier (no FS/network I/O)",
    },
    DecoratorSpec {
        name: "integration",
        level: 1,
        doc: "@integration — integration test tier",
    },
    DecoratorSpec {
        name: "e2e",
        level: 1,
        doc: "@e2e — end-to-end test tier",
    },
    DecoratorSpec {
        name: "span",
        level: 1,
        doc: "@span(\"name\") — emit OpenTelemetry trace span",
    },
    DecoratorSpec {
        name: "retry",
        level: 1,
        doc: "@retry(N) — retry fallible @idempotent function up to N times",
    },
    DecoratorSpec {
        name: "get",
        level: 1,
        doc: "@get(\"/path\") — register HTTP GET route handler for http.app()",
    },
    DecoratorSpec {
        name: "post",
        level: 1,
        doc: "@post(\"/path\") — register HTTP POST route handler for http.app()",
    },
    DecoratorSpec {
        name: "put",
        level: 1,
        doc: "@put(\"/path\") — register HTTP PUT route handler for http.app()",
    },
    DecoratorSpec {
        name: "delete",
        level: 1,
        doc: "@delete(\"/path\") — register HTTP DELETE route handler for http.app()",
    },
    DecoratorSpec {
        name: "patch",
        level: 1,
        doc: "@patch(\"/path\") — register HTTP PATCH route handler for http.app()",
    },
    DecoratorSpec {
        name: "sse",
        level: 1,
        doc: "@sse(\"/path\") — register HTTP Server-Sent Events handler for http.app()",
    },
    DecoratorSpec {
        name: "stream",
        level: 1,
        doc: "@stream(\"/path\") — register chunked HTTP stream handler for http.app()",
    },
    DecoratorSpec {
        name: "middleware",
        level: 1,
        doc: "@middleware(\"/prefix\"?) — register HTTP middleware for http.app()",
    },
    DecoratorSpec {
        name: "group",
        level: 1,
        doc: "@group(\"/prefix\") — scope HTTP route path under a shared URL prefix",
    },
    DecoratorSpec {
        name: "validate",
        level: 1,
        doc: "@validate(BodyType, ParamsType?) — validate HTTP request against PRPL type schemas",
    },
    DecoratorSpec {
        name: "bound",
        level: 2,
        doc: "@bound(N) — loop unroll bound for SMT prove blocks",
    },
    DecoratorSpec {
        name: "idempotent",
        level: 2,
        doc: "@idempotent — attest function is safe to retry",
    },
    DecoratorSpec {
        name: "allow_mutation",
        level: 2,
        doc: "@allow_mutation(\"reason\") — audited in-place mutation escape hatch",
    },
    DecoratorSpec {
        name: "ignore_metric",
        level: 2,
        doc: "@ignore_metric(\"reason\") — audited complexity/line escape hatch",
    },
    DecoratorSpec {
        name: "memory",
        level: 2,
        doc: "@memory(\"tree\"|\"slab\") — module memory backend preference",
    },
    DecoratorSpec {
        name: "pack",
        level: 3,
        doc: "@pack — forbid record field reordering and padding",
    },
    DecoratorSpec {
        name: "align",
        level: 3,
        doc: "@align(N) — explicit byte alignment on record type",
    },
    DecoratorSpec {
        name: "pin",
        level: 3,
        doc: "@pin — pin value in non-moving memory",
    },
    DecoratorSpec {
        name: "gpu",
        level: 3,
        doc: "@gpu — pure compute kernel for SPIR-V/PTX",
    },
    DecoratorSpec {
        name: "stage",
        level: 3,
        doc: "@stage(\"name\") — distributed cluster execution stage",
    },
    DecoratorSpec {
        name: "checkpoint",
        level: 3,
        doc: "@checkpoint — persist closed task state for prpl resume",
    },
    DecoratorSpec {
        name: "allow_unsafe",
        level: 3,
        doc: "@allow_unsafe(\"reason\") — audited FFI extern fn boundary",
    },
];
