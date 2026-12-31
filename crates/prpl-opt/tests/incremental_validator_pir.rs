//! Integration tests for Task 16.6: typed incremental validator PIR (`P8`, `E01..E03`).

use prpl_opt::validator_pir::{
    FieldSchemaRule, ServiceBoundarySpec, StreamedEnvelope, ValidatorReject,
    lower_service_validator, run_incremental_validator,
};

fn sample_spec() -> ServiceBoundarySpec {
    ServiceBoundarySpec {
        max_body_bytes: 128,
        max_headers: 8,
        required_tenant: Some("tenant-alpha".to_owned()),
        fields: vec![
            FieldSchemaRule::Int {
                name: "count".to_owned(),
                min: Some(1),
                max: Some(1000),
                required: true,
            },
            FieldSchemaRule::Text {
                name: "label".to_owned(),
                max_bytes: 32,
                required: true,
            },
            FieldSchemaRule::Bool {
                name: "dry_run".to_owned(),
                required: false,
            },
        ],
    }
}

#[test]
fn valid_streamed_envelope_passes_with_zero_pre_accept_heap_allocs() {
    let program = lower_service_validator(&sample_spec());
    assert_eq!(program.uncharged_heap_allocs_before_accept, 0);

    let headers = [("Host", "api.local"), ("Content-Length", "34")];
    let chunks: [&[u8]; 2] = [b"count=42\nlabel=batch-1\n", b"dry_run=false\n"];
    let env = StreamedEnvelope {
        headers: &headers,
        declared_content_length: Some(37),
        body_chunks: &chunks,
        caller_tenant: Some("tenant-alpha"),
    };

    let receipt = run_incremental_validator(&program, &env).expect("valid envelope must accept");
    assert_eq!(receipt.admitted_bytes, 37);
    assert_eq!(receipt.fields_checked, 3);
    assert_eq!(receipt.pre_accept_heap_allocs, 0);
}

#[test]
fn over_quota_ambiguous_framing_and_cross_tenant_reject_fail_closed() {
    let program = lower_service_validator(&sample_spec());

    // E01: Declared content length over quota rejected before reading body.
    let over_declared = StreamedEnvelope {
        headers: &[("Content-Length", "9999")],
        declared_content_length: Some(9999),
        body_chunks: &[b"count=1\nlabel=ok\n"],
        caller_tenant: Some("tenant-alpha"),
    };
    assert_eq!(
        run_incremental_validator(&program, &over_declared),
        Err(ValidatorReject::QuotaExceeded {
            bytes: 9999,
            limit: 128,
        })
    );

    // E01: Streamed chunks exceeding quota rejected incrementally.
    let big_chunk = [b'a'; 130];
    let over_stream = StreamedEnvelope {
        headers: &[],
        declared_content_length: None,
        body_chunks: &[&big_chunk],
        caller_tenant: Some("tenant-alpha"),
    };
    assert_eq!(
        run_incremental_validator(&program, &over_stream),
        Err(ValidatorReject::QuotaExceeded {
            bytes: 130,
            limit: 128,
        })
    );

    // E02: Simultaneous Content-Length and Transfer-Encoding rejected.
    let ambiguous = StreamedEnvelope {
        headers: &[("Content-Length", "16"), ("Transfer-Encoding", "chunked")],
        declared_content_length: Some(16),
        body_chunks: &[b"count=1\nlabel=ok\n"],
        caller_tenant: Some("tenant-alpha"),
    };
    assert_eq!(
        run_incremental_validator(&program, &ambiguous),
        Err(ValidatorReject::AmbiguousFraming)
    );

    // E03: Cross-tenant caller rejected.
    let wrong_tenant = StreamedEnvelope {
        headers: &[],
        declared_content_length: None,
        body_chunks: &[b"count=1\nlabel=ok\n"],
        caller_tenant: Some("tenant-beta"),
    };
    assert_eq!(
        run_incremental_validator(&program, &wrong_tenant),
        Err(ValidatorReject::TenantMismatch)
    );
}

#[test]
fn schema_bounds_and_missing_required_fields_fail_closed() {
    let program = lower_service_validator(&sample_spec());

    let out_of_range = StreamedEnvelope {
        headers: &[],
        declared_content_length: None,
        body_chunks: &[b"count=5000\nlabel=ok\n"],
        caller_tenant: Some("tenant-alpha"),
    };
    assert_eq!(
        run_incremental_validator(&program, &out_of_range),
        Err(ValidatorReject::InvalidField {
            name: "count".to_owned(),
        })
    );

    let missing = StreamedEnvelope {
        headers: &[],
        declared_content_length: None,
        body_chunks: &[b"count=10\n"],
        caller_tenant: Some("tenant-alpha"),
    };
    assert_eq!(
        run_incremental_validator(&program, &missing),
        Err(ValidatorReject::MissingField {
            name: "label".to_owned(),
        })
    );
}
