//! Preserve dimensions when lowering callable signatures.
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;

#[test]
fn quantity_signatures_keep_input_and_output_dimensions() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/prpl/crates/prpl-pir/quantity_signatures_quantity_signatures_keep_input_and_output_dimens.prpl"
    ));
    let parsed = parse(source, "units.prpl");
    assert!(parsed.diags.is_empty(), "{:?}", parsed.diags);
    let checked = check_program(&parsed.program, "units.prpl");
    let module = lower_program(&parsed.program, &checked);
    let signatures: Vec<_> = module
        .functions
        .iter()
        .map(|f| (f.name.as_str(), f.has_quantity_signature))
        .collect();
    assert_eq!(
        signatures,
        [
            ("scalar", false),
            ("consume", true),
            ("produce", true),
            ("distance", true)
        ]
    );
}
