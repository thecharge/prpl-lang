//! Type checked projections and calls into the offline registry.
use super::{SoundTy, SoundnessCtx};
use prpl_stdlib::iso::registry;
use prpl_syntax::ast::Expr;

/// Resolve a qualified code constant. An unknown code belongs to a known namespace.
#[must_use]
pub fn constant<'a>(base: &'a Expr, key: &str) -> Option<(&'a str, Option<&'static str>)> {
    let Expr::Field { value, field, .. } = base else {
        return None;
    };
    if !matches!(value.as_ref(), Expr::Ident { name, .. } if name == "iso") {
        return None;
    }
    let code = match field.as_str() {
        "CountryCode" => registry::country(key).ok().map(|row| row.code.as_str()),
        "CurrencyCode" => registry::currency_info(key)
            .ok()
            .map(|row| row.code.as_str()),
        _ => return None,
    };
    Some((field, code.filter(|value| *value == key)))
}

fn row<const N: usize>(name: &str, members: [(&str, SoundTy); N]) -> SoundTy {
    SoundTy::Record {
        name: Some(name.to_owned()),
        fields: members
            .into_iter()
            .map(|(key, ty)| (key.to_owned(), ty))
            .collect(),
        nominal: false,
    }
}

fn parsed(field: &str) -> Option<SoundTy> {
    use SoundTy::{Int, List, Optional, Text};
    let optional = || Optional(Box::new(Text));
    Some(match field {
        "phone" => row(
            "iso.Phone",
            [
                ("normalized", Text),
                ("calling_code", Text),
                ("national", Text),
            ],
        ),
        "iban_info" => row(
            "iso.Iban",
            [
                ("normalized", Text),
                ("country", Text),
                ("check_digits", Text),
                ("bban", Text),
            ],
        ),
        "bic" | "ulid" | "mac_addr" | "cidr" | "hostname" | "mime_type" | "language_tag" => Text,
        "bic_info" => row(
            "iso.Bic",
            [
                ("normalized", Text),
                ("institution", Text),
                ("country", Text),
                ("location", Text),
                ("branch", optional()),
            ],
        ),
        "email_info" => row(
            "iso.Email",
            [("normalized", Text), ("local", Text), ("domain", Text)],
        ),
        "uuid_info" => row(
            "iso.Uuid",
            [
                ("normalized", Text),
                ("version", Int(None, None)),
                ("variant", Text),
            ],
        ),
        "url_info" => row(
            "iso.Url",
            [
                ("scheme", Text),
                ("authority", Text),
                ("path", Text),
                ("query", optional()),
                ("fragment", optional()),
            ],
        ),
        "ip_info" => row(
            "iso.IpAddress",
            [
                ("version", Int(None, None)),
                ("bytes", List(Box::new(Int(None, None)))),
            ],
        ),
        "semver_info" => row(
            "iso.Version",
            [
                ("major", Text),
                ("minor", Text),
                ("patch", Text),
                ("prerelease", optional()),
                ("build", optional()),
            ],
        ),
        "semver_compare" => Int(None, None),
        _ => return None,
    })
}

fn output(field: &str) -> Option<SoundTy> {
    use SoundTy::{Bool, Int, List, Optional, Text};
    let ty = match field {
        "country" | "countries" => row(
            "iso.Country",
            [
                ("code", Text),
                ("alpha3", Text),
                ("numeric", Text),
                ("name", Text),
            ],
        ),
        "currency_info" | "currencies" => row(
            "iso.CurrencyInfo",
            [
                ("code", Text),
                ("numeric", Text),
                ("name", Text),
                ("minor_units", Optional(Box::new(Int(None, None)))),
            ],
        ),
        "country_currencies" => row(
            "iso.CurrencyPeriod",
            [
                ("country", Text),
                ("currency", Text),
                ("from", Optional(Box::new(Text))),
                ("to", Optional(Box::new(Text))),
                ("tender", Bool),
            ],
        ),
        _ => return parsed(field),
    };
    Some(match field {
        "countries" | "currencies" | "country_currencies" => List(Box::new(ty)),
        _ => ty,
    })
}

impl SoundnessCtx<'_> {
    pub(super) fn infer_registry(&mut self, field: &str, args: &[SoundTy], line: usize) -> SoundTy {
        let Some(ty) = output(field) else {
            return SoundTy::Unknown;
        };
        let arity = match field {
            "countries" | "currencies" => 0,
            "semver_compare" => 2,
            _ => 1,
        };
        let name = format!("iso.{field}");
        if args.len() == arity {
            for value in args {
                self.check_argument_type(&name, line, value, &SoundTy::Text, false);
            }
        } else {
            self.diags.push(prpl_diag::expressions::argument_count(
                self.file, line, &name,
            ));
        }
        if arity > 0 {
            SoundTy::Result(Box::new(ty), "ValidationError".to_owned())
        } else {
            ty
        }
    }
}
