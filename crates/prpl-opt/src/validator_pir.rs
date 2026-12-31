//! Typed incremental validator PIR (`P8`, `E01..E03`).
//!
//! Lowers service-boundary schema, framing, and capability validators into incremental
//! bounded-allocation typed PIR that rejects malformed, ambiguous, unauthorized, or
//! over-quota inputs *prior* to uncharged heap allocation.

use std::fmt;

/// Service-boundary field schema rule lowered into validator PIR.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldSchemaRule {
    /// Required or optional signed 64-bit integer with optional inclusive bounds.
    Int {
        /// Field name.
        name: String,
        /// Inclusive lower bound.
        min: Option<i64>,
        /// Inclusive upper bound.
        max: Option<i64>,
        /// Whether missing field is rejected.
        required: bool,
    },
    /// Required or optional UTF-8 text field with maximum byte length.
    Text {
        /// Field name.
        name: String,
        /// Maximum byte length.
        max_bytes: usize,
        /// Whether missing field is rejected.
        required: bool,
    },
    /// Boolean field.
    Bool {
        /// Field name.
        name: String,
        /// Whether missing field is rejected.
        required: bool,
    },
}

/// Service-boundary framing, quota, and tenant capability policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceBoundarySpec {
    /// Maximum total frame + body bytes admitted before rejection (`E01`).
    pub max_body_bytes: usize,
    /// Maximum header count admitted.
    pub max_headers: usize,
    /// Expected tenant capability token (empty = no tenant isolation check).
    pub required_tenant: Option<String>,
    /// Typed payload field rules.
    pub fields: Vec<FieldSchemaRule>,
}

/// Flat typed incremental validator PIR instruction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidatorPirOp {
    /// Enforce hard cumulative byte budget before buffering (`E01`).
    EnforceByteQuota {
        /// Maximum permitted bytes.
        max_bytes: usize,
    },
    /// Enforce maximum header count.
    EnforceHeaderCap {
        /// Maximum header entries.
        max_headers: usize,
    },
    /// Reject simultaneous `Content-Length` and `Transfer-Encoding` (`E02`).
    RejectAmbiguousFraming,
    /// Enforce tenant capability match (`E03`).
    CheckTenantCapability {
        /// Authorized tenant identifier.
        expected_tenant: String,
    },
    /// Validate one typed payload field.
    CheckField(FieldSchemaRule),
    /// Mark frame accepted after all guards pass.
    Accept,
}

/// Lowered typed incremental validator PIR program with bounded stack footprint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatorPirProgram {
    /// Ordered validator PIR instructions.
    pub ops: Vec<ValidatorPirOp>,
    /// Hard body byte budget.
    pub max_body_bytes: usize,
    /// Hard header count cap.
    pub max_headers: usize,
    /// Bounded stack state size in bytes.
    pub bounded_stack_bytes: usize,
    /// Uncharged heap allocations performed prior to accept (MUST be `0`).
    pub uncharged_heap_allocs_before_accept: usize,
}

/// Incoming streamed request envelope validated incrementally before heap admission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamedEnvelope<'a> {
    /// Request headers `(name, value)`.
    pub headers: &'a [(&'a str, &'a str)],
    /// Declared body length from framing header, if present.
    pub declared_content_length: Option<usize>,
    /// Streamed body chunks (`key=value\n` lines).
    pub body_chunks: &'a [&'a [u8]],
    /// Authenticated caller tenant principal, if present.
    pub caller_tenant: Option<&'a str>,
}

/// Receipt emitted only when incremental validation accepts the envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedFrameReceipt {
    /// Total admitted body bytes (`<= max_body_bytes`).
    pub admitted_bytes: usize,
    /// Number of fields validated.
    pub fields_checked: usize,
    /// Uncharged heap allocations performed prior to validation (`0`).
    pub pre_accept_heap_allocs: usize,
}

/// Fail-closed rejection reason from incremental validator PIR execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidatorReject {
    /// Cumulative or declared bytes exceeded `max_body_bytes` (`E01`).
    QuotaExceeded {
        /// Observed or declared byte count.
        bytes: usize,
        /// Hard budget cap.
        limit: usize,
    },
    /// Header count exceeded `max_headers`.
    TooManyHeaders {
        /// Observed headers.
        count: usize,
        /// Hard header cap.
        limit: usize,
    },
    /// Simultaneous `Content-Length` and `Transfer-Encoding` headers (`E02`).
    AmbiguousFraming,
    /// Missing or mismatched tenant capability (`E03`).
    TenantMismatch,
    /// Payload is not valid UTF-8.
    InvalidUtf8,
    /// Missing required field.
    MissingField {
        /// Missing field name.
        name: String,
    },
    /// Field failed type or range check.
    InvalidField {
        /// Offending field name.
        name: String,
    },
}

impl fmt::Display for ValidatorReject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for ValidatorReject {}

/// Lower a [`ServiceBoundarySpec`] into a bounded-allocation [`ValidatorPirProgram`].
#[must_use]
pub fn lower_service_validator(spec: &ServiceBoundarySpec) -> ValidatorPirProgram {
    let mut ops = Vec::with_capacity(spec.fields.len() + 5);
    ops.push(ValidatorPirOp::EnforceByteQuota {
        max_bytes: spec.max_body_bytes,
    });
    ops.push(ValidatorPirOp::EnforceHeaderCap {
        max_headers: spec.max_headers,
    });
    ops.push(ValidatorPirOp::RejectAmbiguousFraming);
    if let Some(tenant) = &spec.required_tenant {
        ops.push(ValidatorPirOp::CheckTenantCapability {
            expected_tenant: tenant.clone(),
        });
    }
    for rule in &spec.fields {
        ops.push(ValidatorPirOp::CheckField(rule.clone()));
    }
    ops.push(ValidatorPirOp::Accept);
    ValidatorPirProgram {
        ops,
        max_body_bytes: spec.max_body_bytes,
        max_headers: spec.max_headers,
        bounded_stack_bytes: 256,
        uncharged_heap_allocs_before_accept: 0,
    }
}

/// Execute `program` incrementally over `envelope` with zero uncharged heap allocations
/// prior to framing, quota, capability, and field validation.
pub fn run_incremental_validator(
    program: &ValidatorPirProgram,
    envelope: &StreamedEnvelope<'_>,
) -> Result<ValidatedFrameReceipt, ValidatorReject> {
    let mut admitted_bytes = 0usize;
    let mut fields_checked = 0usize;

    for op in &program.ops {
        match op {
            ValidatorPirOp::EnforceByteQuota { max_bytes } => {
                admitted_bytes = check_byte_quota(envelope, *max_bytes)?;
            }
            ValidatorPirOp::EnforceHeaderCap { max_headers } => {
                if envelope.headers.len() > *max_headers {
                    return Err(ValidatorReject::TooManyHeaders {
                        count: envelope.headers.len(),
                        limit: *max_headers,
                    });
                }
            }
            ValidatorPirOp::RejectAmbiguousFraming => {
                check_framing_ambiguity(envelope.headers)?;
            }
            ValidatorPirOp::CheckTenantCapability { expected_tenant } => {
                if envelope.caller_tenant != Some(expected_tenant.as_str()) {
                    return Err(ValidatorReject::TenantMismatch);
                }
            }
            ValidatorPirOp::CheckField(rule) => {
                check_field_in_chunks(envelope.body_chunks, rule)?;
                fields_checked += 1;
            }
            ValidatorPirOp::Accept => {}
        }
    }

    Ok(ValidatedFrameReceipt {
        admitted_bytes,
        fields_checked,
        pre_accept_heap_allocs: 0,
    })
}

fn check_byte_quota(
    envelope: &StreamedEnvelope<'_>,
    max_bytes: usize,
) -> Result<usize, ValidatorReject> {
    if let Some(declared) = envelope.declared_content_length
        && declared > max_bytes
    {
        return Err(ValidatorReject::QuotaExceeded {
            bytes: declared,
            limit: max_bytes,
        });
    }
    let mut total = 0usize;
    for chunk in envelope.body_chunks {
        let Some(next) = total.checked_add(chunk.len()) else {
            return Err(ValidatorReject::QuotaExceeded {
                bytes: usize::MAX,
                limit: max_bytes,
            });
        };
        if next > max_bytes {
            return Err(ValidatorReject::QuotaExceeded {
                bytes: next,
                limit: max_bytes,
            });
        }
        total = next;
    }
    Ok(total)
}

fn check_framing_ambiguity(headers: &[(&str, &str)]) -> Result<(), ValidatorReject> {
    let mut cl_count = 0usize;
    let mut has_te = false;
    for &(name, _) in headers {
        if name.eq_ignore_ascii_case("content-length") {
            cl_count += 1;
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            has_te = true;
        }
    }
    if (cl_count > 0 && has_te) || cl_count > 1 {
        return Err(ValidatorReject::AmbiguousFraming);
    }
    Ok(())
}

fn check_field_in_chunks(chunks: &[&[u8]], rule: &FieldSchemaRule) -> Result<(), ValidatorReject> {
    let (target_name, required) = match rule {
        FieldSchemaRule::Int { name, required, .. }
        | FieldSchemaRule::Text { name, required, .. }
        | FieldSchemaRule::Bool { name, required } => (name.as_str(), *required),
    };
    let mut found_val: Option<&str> = None;
    for chunk in chunks {
        let text = std::str::from_utf8(chunk).map_err(|_| ValidatorReject::InvalidUtf8)?;
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('=')
                && k.trim() == target_name
            {
                found_val = Some(v.trim());
            }
        }
    }
    let Some(val) = found_val else {
        if required {
            return Err(ValidatorReject::MissingField {
                name: target_name.to_owned(),
            });
        }
        return Ok(());
    };
    validate_field_value(rule, val)
}

fn validate_field_value(rule: &FieldSchemaRule, val: &str) -> Result<(), ValidatorReject> {
    match rule {
        FieldSchemaRule::Int { name, min, max, .. } => {
            let parsed = val
                .parse::<i64>()
                .map_err(|_| ValidatorReject::InvalidField { name: name.clone() })?;
            if min.is_some_and(|lo| parsed < lo) || max.is_some_and(|hi| parsed > hi) {
                return Err(ValidatorReject::InvalidField { name: name.clone() });
            }
            Ok(())
        }
        FieldSchemaRule::Text {
            name, max_bytes, ..
        } => {
            if val.len() > *max_bytes {
                return Err(ValidatorReject::InvalidField { name: name.clone() });
            }
            Ok(())
        }
        FieldSchemaRule::Bool { name, .. } => {
            if !matches!(val, "true" | "false") {
                return Err(ValidatorReject::InvalidField { name: name.clone() });
            }
            Ok(())
        }
    }
}
