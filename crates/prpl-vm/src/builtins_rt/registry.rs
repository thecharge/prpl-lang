//! Materialize independent PRPL records from the immutable code tables.
use crate::eval::validation_err;
use crate::value::Value;
use prpl_stdlib::iso::registry::{self, Association, Country, Currency};
use prpl_stdlib::iso::{self, parts, versions};

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

fn row<const N: usize>(entries: [(&str, Value); N]) -> Value {
    Value::Record(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}

fn country(c: &Country) -> Value {
    row([
        ("code", text(c.code.as_str())),
        ("alpha3", text(c.alpha3)),
        ("numeric", text(c.numeric)),
        ("name", text(c.name)),
    ])
}

fn currency(c: &Currency) -> Value {
    row([
        ("code", text(c.code.as_str())),
        ("numeric", text(c.numeric)),
        ("name", text(c.name)),
        (
            "minor_units",
            c.minor_units
                .map_or(Value::Null, |v| Value::Int(i64::from(v))),
        ),
    ])
}

fn association(a: &Association) -> Value {
    row([
        ("country", text(a.country.as_str())),
        ("currency", text(a.currency)),
        ("from", a.from.map_or(Value::Null, text)),
        ("to", a.to.map_or(Value::Null, text)),
        ("tender", Value::Bool(a.tender)),
    ])
}

fn phone(normalized: &str) -> Result<Value, &'static str> {
    let digits = &normalized[1..];
    let len = parts::calling_code_len(digits)?;
    Ok(row([
        ("normalized", text(normalized)),
        ("calling_code", text(&digits[..len])),
        ("national", text(&digits[len..])),
    ]))
}

fn optional(value: Option<&str>) -> Value {
    value.map_or(Value::Null, text)
}

fn address(raw: &str) -> Result<Value, &'static str> {
    use std::net::IpAddr;
    let ip: IpAddr = raw
        .trim()
        .parse()
        .map_err(|_| prpl_diag::native::INVALID_IP_ADDR)?;
    let (version, bytes) = match ip {
        IpAddr::V4(addr) => (4, addr.octets().to_vec()),
        IpAddr::V6(addr) => (6, addr.octets().to_vec()),
    };
    let octets = bytes
        .into_iter()
        .map(|b| Value::Int(i64::from(b)))
        .collect();
    Ok(row([
        ("version", Value::Int(version)),
        ("bytes", Value::List(octets)),
    ]))
}

fn invalid_input(func: &str, raw: &str) -> Option<&'static str> {
    let restricted = !raw.is_ascii() || raw.contains(['\x0b', '\x0c']);
    if restricted && func != "url_info" {
        return Some(match func {
            "phone" => prpl_diag::native::INVALID_E164,
            "iban_info" => prpl_diag::native::INVALID_IBAN,
            "bic" | "bic_info" => prpl_diag::native::INVALID_BIC,
            "email_info" => prpl_diag::native::INVALID_EMAIL,
            "uuid_info" => prpl_diag::native::INVALID_UUID,
            "ip_info" => prpl_diag::native::INVALID_IP_ADDR,
            "semver_compare" | "semver_info" => prpl_diag::native::INVALID_SEMVER,
            _ => return None,
        });
    }
    None
}

fn parsed(func: &str, raw: &str, second: Option<&Value>) -> Option<Result<Value, &'static str>> {
    let raw = raw.trim_matches([' ', '\t', '\r', '\n']);
    if let Some(message) = invalid_input(func, raw) {
        return Some(Err(message));
    }
    Some(match func {
        "phone" => iso::e164(raw).and_then(|value| phone(&value)),
        "iban_info" => parts::assigned_iban(raw).map(|s| {
            row([
                ("normalized", text(&s)),
                ("country", text(&s[..2])),
                ("check_digits", text(&s[2..4])),
                ("bban", text(&s[4..])),
            ])
        }),
        "bic" => parts::bic(raw).map(Value::Text),
        "bic_info" => parts::bic(raw).map(|s| {
            row([
                ("normalized", text(&s)),
                ("institution", text(&s[..4])),
                ("country", text(&s[4..6])),
                ("location", text(&s[6..8])),
                ("branch", optional(s.get(8..).filter(|v| !v.is_empty()))),
            ])
        }),
        "email_info" => iso::email(raw).map(|s| {
            let (local, domain) = s.split_once('@').expect("validated email");
            row([
                ("normalized", text(&s)),
                ("local", text(local)),
                ("domain", text(domain)),
            ])
        }),
        "uuid_info" => parts::versioned_uuid(raw).map(|(s, version)| {
            row([
                ("normalized", Value::Text(s)),
                ("version", Value::Int(i64::from(version))),
                ("variant", text("10")),
            ])
        }),
        "url_info" => parts::url_parts(raw).map(|v| {
            row([
                ("scheme", text(v.scheme)),
                ("authority", text(v.authority)),
                ("path", text(v.path)),
                ("query", optional(v.query)),
                ("fragment", optional(v.fragment)),
            ])
        }),
        "ip_info" => address(raw),
        "semver_info" => versions::parse(raw).map(|v| {
            row([
                ("major", text(v.major)),
                ("minor", text(v.minor)),
                ("patch", text(v.patch)),
                ("prerelease", optional(v.prerelease)),
                ("build", optional(v.build)),
            ])
        }),
        "semver_compare" => {
            let (Value::Text(other) | Value::JsonText(other)) = second? else {
                return None;
            };
            versions::compare(raw, other).map(|order| Value::Int(order as i64))
        }
        _ => return None,
    })
}

pub(super) fn call(func: &str, raw: &str, second: Option<&Value>) -> Option<Value> {
    let result = match func {
        "countries" => Ok(Value::List(
            registry::COUNTRIES.iter().map(country).collect(),
        )),
        "currencies" => Ok(Value::List(
            registry::CURRENCIES.iter().map(currency).collect(),
        )),
        "country" => registry::country(raw).map(country),
        "currency_info" => registry::currency_info(raw).map(currency),
        "country_currencies" => registry::country_currencies(raw)
            .map(|rows| Value::List(rows.iter().map(association).collect())),
        "language_tag" => iso::formats::language_tag(raw).map(Value::Text),
        "ulid" => iso::formats::ulid(raw).map(Value::Text),
        "cidr" => iso::formats::cidr(raw).map(Value::Text),
        "mac_addr" => iso::formats::mac_addr(raw).map(Value::Text),
        "hostname" => iso::formats::hostname(raw).map(Value::Text),
        "mime_type" => iso::formats::mime_type(raw).map(Value::Text),
        _ => parsed(func, raw, second)?,
    };
    Some(result.unwrap_or_else(|message| {
        validation_err(
            if matches!(func, "country" | "currency_info" | "country_currencies") {
                raw
            } else {
                func
            },
            message,
        )
    }))
}
