//! Emit Unicode data only for programs that import the tokenizer.
use std::fmt::Write as _;

pub(super) fn emit(out: &mut String) {
    let notice = include_str!("../../../prpl-stdlib/src/bpe/data/LICENSE-UNICODE");
    writeln!(out, "\n/*{notice}*/").unwrap();
    for (name, width, csv) in [
        (
            "classes",
            3,
            include_str!("../../../prpl-stdlib/src/bpe/data/classes.csv"),
        ),
        (
            "expanded",
            5,
            include_str!("../../../prpl-stdlib/src/bpe/data/expanded.csv"),
        ),
        (
            "pairs",
            3,
            include_str!("../../../prpl-stdlib/src/bpe/data/pairs.csv"),
        ),
    ] {
        writeln!(out, "static const uint32_t bpe_{name}[][{width}] = {{").unwrap();
        for row in csv.lines() {
            writeln!(out, "{{{row}}},").unwrap();
        }
        out.push_str("};\n");
    }
    out.push_str(concat!(
        include_str!("../../c_src/bpe_model.c"),
        include_str!("../../c_src/bpe_pipeline.c"),
        include_str!("../../c_src/bpe_queue.c"),
        include_str!("../../c_src/bpe_unicode.c"),
        include_str!("../../c_src/std_bpe.c")
    ));
}
