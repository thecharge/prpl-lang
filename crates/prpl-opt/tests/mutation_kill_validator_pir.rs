//! Mutation-killing unit tests for `prpl_opt::validator_pir`.

use prpl_opt::validator_pir::{
    FieldSchemaRule, ServiceBoundarySpec, StreamedEnvelope, ValidatorPirOp, ValidatorReject,
    lower_service_validator, run_incremental_validator,
};

fn spec() -> ServiceBoundarySpec {
    ServiceBoundarySpec {
        max_body_bytes: 32,
        max_headers: 2,
        required_tenant: None,
        fields: vec![
            FieldSchemaRule::Int {
                name: "n".to_owned(),
                min: Some(10),
                max: Some(20),
                required: true,
            },
            FieldSchemaRule::Text {
                name: "s".to_owned(),
                max_bytes: 4,
                required: false,
            },
            FieldSchemaRule::Bool {
                name: "b".to_owned(),
                required: false,
            },
        ],
    }
}

#[test]
fn lower_emits_header_cap_and_accept_and_enforces_exact_boundaries() {
    let program = lower_service_validator(&spec());
    assert!(
        program
            .ops
            .iter()
            .any(|op| matches!(op, ValidatorPirOp::EnforceHeaderCap { max_headers: 2 }))
    );
    assert!(matches!(program.ops.last(), Some(ValidatorPirOp::Accept)));

    // Exact boundary: 2 headers, declared_content_length == 32, body len == 32, n == 10, s len == 4, b == true
    let body = b"n=10\ns=abcd\nb=true\nxxxxxxxxxxxxx";
    assert_eq!(body.len(), 32);
    let env_exact = StreamedEnvelope {
        headers: &[("A", "1"), ("Content-Length", "32")],
        declared_content_length: Some(32),
        body_chunks: &[body],
        caller_tenant: None,
    };
    let ok = run_incremental_validator(&program, &env_exact).expect("exact boundary accepted");
    assert_eq!(ok.admitted_bytes, 32);

    // Exact upper int boundary n == 20 and optional fields omitted
    let env_hi = StreamedEnvelope {
        headers: &[("Transfer-Encoding", "chunked")],
        declared_content_length: None,
        body_chunks: &[b"n=20\n"],
        caller_tenant: None,
    };
    assert!(run_incremental_validator(&program, &env_hi).is_ok());

    // 3 headers > max_headers (2) -> TooManyHeaders
    let env_hdrs = StreamedEnvelope {
        headers: &[("A", "1"), ("B", "2"), ("C", "3")],
        declared_content_length: None,
        body_chunks: &[b"n=10\n"],
        caller_tenant: None,
    };
    assert_eq!(
        run_incremental_validator(&program, &env_hdrs),
        Err(ValidatorReject::TooManyHeaders { count: 3, limit: 2 })
    );
}

#[test]
fn framing_utf8_and_field_validation_boundaries() {
    let program = lower_service_validator(&spec());

    // Duplicate Content-Length -> AmbiguousFraming
    let dup_cl = StreamedEnvelope {
        headers: &[("Content-Length", "5"), ("Content-Length", "5")],
        declared_content_length: Some(5),
        body_chunks: &[b"n=10\n"],
        caller_tenant: None,
    };
    assert_eq!(
        run_incremental_validator(&program, &dup_cl),
        Err(ValidatorReject::AmbiguousFraming)
    );

    // Invalid UTF-8 chunk -> InvalidUtf8
    let bad_utf8 = StreamedEnvelope {
        headers: &[],
        declared_content_length: None,
        body_chunks: &[&[0xff, 0xfe]],
        caller_tenant: None,
    };
    assert_eq!(
        run_incremental_validator(&program, &bad_utf8),
        Err(ValidatorReject::InvalidUtf8)
    );
}

#[test]
fn field_schema_boundary_rejections() {
    let program = lower_service_validator(&spec());

    // Non-integer value for Int field -> InvalidField
    let bad_int = StreamedEnvelope {
        headers: &[],
        declared_content_length: None,
        body_chunks: &[b"n=abc\n"],
        caller_tenant: None,
    };
    assert_eq!(
        run_incremental_validator(&program, &bad_int),
        Err(ValidatorReject::InvalidField {
            name: "n".to_owned()
        })
    );

    // Below min (9 < 10) -> InvalidField
    let below_min = StreamedEnvelope {
        headers: &[],
        declared_content_length: None,
        body_chunks: &[b"n=9\n"],
        caller_tenant: None,
    };
    assert_eq!(
        run_incremental_validator(&program, &below_min),
        Err(ValidatorReject::InvalidField {
            name: "n".to_owned()
        })
    );

    // Above max (21 > 20) -> InvalidField
    let above_max = StreamedEnvelope {
        headers: &[],
        declared_content_length: None,
        body_chunks: &[b"n=21\n"],
        caller_tenant: None,
    };
    assert_eq!(
        run_incremental_validator(&program, &above_max),
        Err(ValidatorReject::InvalidField {
            name: "n".to_owned()
        })
    );

    // Text exceeding max_bytes (5 > 4) -> InvalidField
    let long_text = StreamedEnvelope {
        headers: &[],
        declared_content_length: None,
        body_chunks: &[b"n=10\ns=abcde\n"],
        caller_tenant: None,
    };
    assert_eq!(
        run_incremental_validator(&program, &long_text),
        Err(ValidatorReject::InvalidField {
            name: "s".to_owned()
        })
    );

    // Invalid bool -> InvalidField
    let bad_bool = StreamedEnvelope {
        headers: &[],
        declared_content_length: None,
        body_chunks: &[b"n=10\nb=yes\n"],
        caller_tenant: None,
    };
    assert_eq!(
        run_incremental_validator(&program, &bad_bool),
        Err(ValidatorReject::InvalidField {
            name: "b".to_owned()
        })
    );
}
