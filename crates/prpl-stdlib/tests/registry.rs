//! Independent integrity and round-trip checks for the reviewed registry snapshots.
use prpl_stdlib::iso::registry::{
    ASSOCIATIONS, COUNTRIES, CURRENCIES, CountryCode, CurrencyCode, country, country_currencies,
    currency_info,
};
use sha2::{Digest, Sha256};

#[test]
fn pin_snapshots_and_license() {
    for (bytes, expected) in [
        (
            include_bytes!("../src/iso/countries.rs").as_slice(),
            "7e78d2a6eda1180265d436b1cce6768f90caab1dde6afa10f4d971bf3b4d04b2",
        ),
        (
            include_bytes!("../src/iso/currencies.rs").as_slice(),
            "77631dd07fba089524b5c344406ba9c535a4d67f595b31759bf698a7f787e5a0",
        ),
        (
            include_bytes!("../src/iso/associations.rs").as_slice(),
            "83ca2c21289b2b7ba5e3f5cb10923df9d9697b7f04d695c34697b5bef1c1e113",
        ),
        (
            include_bytes!("../src/iso/UNICODE-LICENSE").as_slice(),
            "65eb33419e22a297550a811b5b535f5e532f9a7e0114b516c0ea18afd53c3804",
        ),
    ] {
        assert_eq!(format!("{:x}", Sha256::digest(bytes)), expected);
    }
}

#[test]
fn assigned_identifiers_round_trip() {
    assert_eq!(COUNTRIES.len(), 249);
    assert_eq!(CURRENCIES.len(), 178);
    assert!(COUNTRIES.windows(2).all(|pair| pair[0].code < pair[1].code));
    assert!(
        CURRENCIES
            .windows(2)
            .all(|pair| pair[0].code < pair[1].code)
    );
    for row in COUNTRIES {
        assert_eq!(country(row.code.as_str()), Ok(row));
        assert_eq!(row.numeric.len(), 3);
        assert!(row.numeric.bytes().all(|b| b.is_ascii_digit()));
        assert_eq!(row.alpha3.len(), 3);
    }
    for row in CURRENCIES {
        assert_eq!(currency_info(row.code.as_str()), Ok(row));
        assert_eq!(row.numeric.len(), 3);
        assert!(row.numeric.bytes().all(|b| b.is_ascii_digit()));
    }
}

#[test]
fn preserve_zeroes_and_absent_precision() {
    assert_eq!(country(" af ").unwrap().numeric, "004");
    assert_eq!(country("bg").unwrap().code, CountryCode::BG);
    assert_eq!(currency_info("eur").unwrap().code, CurrencyCode::EUR);
    for (key, units) in [
        ("XAU", None),
        ("JPY", Some(0)),
        ("EUR", Some(2)),
        ("BHD", Some(3)),
        ("CLF", Some(4)),
    ] {
        assert_eq!(currency_info(key).unwrap().minor_units, units);
    }
}

#[test]
fn intervals_are_lossless() {
    assert_eq!(ASSOCIATIONS.len(), 464);
    let joined: Vec<_> = COUNTRIES
        .iter()
        .flat_map(|row| country_currencies(row.code.as_str()).unwrap())
        .copied()
        .collect();
    assert_eq!(joined, ASSOCIATIONS);
    let bg = country_currencies("BG").unwrap();
    assert_eq!((bg[0].currency, bg[0].from), ("EUR", Some("2026-01-01")));
    assert_eq!((bg[1].currency, bg[1].to), ("BGN", Some("2026-01-31")));
    assert!(currency_info("BGN").is_err());
    let panama = country_currencies("PA").unwrap();
    assert_eq!(
        panama.iter().map(|r| r.currency).collect::<Vec<_>>(),
        ["PAB", "USD"]
    );
    assert!(panama.iter().all(|p| p.tender && p.to.is_none()));
    assert!(!country_currencies("AQ").unwrap()[0].tender);
    assert!(country_currencies("ZZ").is_err());
}
