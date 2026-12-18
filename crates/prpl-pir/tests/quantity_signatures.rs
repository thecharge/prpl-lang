//! Preserve dimensions when lowering callable signatures.
use prpl_check::check_program;
use prpl_pir::lower_program;
use prpl_syntax::parse;

#[test]
fn quantity_signatures_keep_input_and_output_dimensions() {
    let source = "fn scalar(x: float): float { return x }\n\
                  fn consume(x: float<m>): int { return 1 }\n\
                  fn produce(): float<m> { return 1.0<m> }\n\
                  fn distance(x: float<m>): float<m> { return x }";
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
