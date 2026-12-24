//! Offline code tables. Numeric identifiers are strings so leading zeroes survive.

/// Notice for the bundled CLDR data, also carried into emitted C.
pub const NOTICE: &str = include_str!("UNICODE-LICENSE");

/// One currently assigned country or territory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Country {
    /// Alpha-2 identifier.
    pub code: CountryCode,
    /// Three-letter identifier.
    pub alpha3: &'static str,
    /// Three decimal digits, including leading zeroes.
    pub numeric: &'static str,
    /// English display name.
    pub name: &'static str,
}

/// One currency, fund, or special accounting code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Currency {
    /// Three-letter identifier.
    pub code: CurrencyCode,
    /// Three decimal digits, including leading zeroes.
    pub numeric: &'static str,
    /// English display name.
    pub name: &'static str,
    /// Number of decimal places, when defined.
    pub minor_units: Option<u8>,
}

/// Dates as recorded by CLDR. Historic currencies can be absent from the current table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Association {
    /// Assigned territory.
    pub country: CountryCode,
    /// Current or historical code.
    pub currency: &'static str,
    /// First recorded date, if known.
    pub from: Option<&'static str>,
    /// Last recorded date, if known.
    pub to: Option<&'static str>,
    /// Whether CLDR classifies this as tender.
    pub tender: bool,
}

macro_rules! codes {
    ($name:ident, $($code:ident),+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
        /// Alphabetic identifier from the pinned registry.
        pub enum $name { $(#[doc = stringify!($code)] $code),+ }
        impl $name {
            /// Uppercase alphabetic identifier.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$code => stringify!($code)),+ }
            }
        }
    };
}

macro_rules! countries {
    ($($code:ident, $alpha3:literal, $numeric:literal, $name:literal;)+) => {
        codes!(CountryCode, $($code),+);
        /// Rows sorted by country or currency code.
        pub static COUNTRIES: &[Country] = &[$(Country {
            code: CountryCode::$code, alpha3: $alpha3, numeric: $numeric, name: $name,
        }),+];
    };
}

macro_rules! currencies {
    ($($code:ident, $numeric:literal, $name:literal, $digits:expr;)+) => {
        codes!(CurrencyCode, $($code),+);
        /// Rows sorted by country or currency code.
        pub static CURRENCIES: &[Currency] = &[$(Currency {
            code: CurrencyCode::$code, numeric: $numeric, name: $name, minor_units: $digits,
        }),+];
    };
}

macro_rules! associations {
    ($($country:ident, $unit:literal, $from:expr, $to:expr, $tender:literal;)+) => {
        /// Rows sorted by country or currency code.
        pub static ASSOCIATIONS: &[Association] = &[$(Association {
            country: CountryCode::$country, currency: $unit, from: $from, to: $to, tender: $tender,
        }),+];
    };
}

include!("countries.rs");
include!("currencies.rs");
include!("associations.rs");

/// Lookup accepts the same four ASCII whitespace characters as the native runtime.
fn normalized<const N: usize>(raw: &str) -> Option<[u8; N]> {
    let mut bytes: [u8; N] = raw
        .trim_matches([' ', '\t', '\r', '\n'])
        .as_bytes()
        .try_into()
        .ok()?;
    bytes.make_ascii_uppercase();
    Some(bytes)
}

/// Find an assigned country by alpha-2 code.
pub fn country(raw: &str) -> Result<&'static Country, &'static str> {
    let error = prpl_diag::native::INVALID_COUNTRY_CODE;
    let key = normalized::<2>(raw).ok_or(error)?;
    let index = COUNTRIES
        .binary_search_by(|row| row.code.as_str().as_bytes().cmp(&key))
        .map_err(|_| error)?;
    Ok(&COUNTRIES[index])
}

/// Find a current code, including funds and special units.
pub fn currency_info(raw: &str) -> Result<&'static Currency, &'static str> {
    let error = prpl_diag::native::INVALID_CURRENCY;
    let key = normalized::<3>(raw).ok_or(error)?;
    let index = CURRENCIES
        .binary_search_by(|row| row.code.as_str().as_bytes().cmp(&key))
        .map_err(|_| error)?;
    Ok(&CURRENCIES[index])
}

/// All recorded intervals for a country in source order.
pub fn country_currencies(raw: &str) -> Result<&'static [Association], &'static str> {
    let code = country(raw)?.code;
    let first = ASSOCIATIONS.partition_point(|row| row.country < code);
    let last = ASSOCIATIONS.partition_point(|row| row.country <= code);
    Ok(&ASSOCIATIONS[first..last])
}
