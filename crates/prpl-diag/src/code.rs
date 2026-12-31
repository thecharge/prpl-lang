//! Normative codes and metadata for diagnostics and generated reference pages.

use crate::{CatalogEntry, Severity};

macro_rules! catalog {
    ($($code:ident, $severity:ident, $summary:literal, $rule:literal;)+) => {
        $(
            #[doc = concat!("Diagnostic identifier for specification rule `", $rule, "`.")]
            pub const $code: &str = stringify!($code);
        )+
        /// Diagnostic identifiers embedded in generated native programs.
        pub const C_HEADER: &str = concat!($(
            "#define PRPL_CODE_", stringify!($code), " \"", stringify!($code), "\"\n",
        )+);
        /// Normative entries in diagnostic reference order.
        pub const CATALOG: &[CatalogEntry] = &[
            $(CatalogEntry { code: $code, severity: Severity::$severity, summary: $summary, rule: $rule },)+
        ];
    };
}

catalog! {
    E001, Error, "Syntax error or reserved word used as a name.", "S-LEX-3";
    E002, Error, "Unknown name or private name of another package.", "S-PKG-3";
    E003, Error, "A value without mut cannot change.", "S-VAL-3";
    E004, Error, "A cap loop cannot change an outside value.", "S-CON-4";
    E005, Error, "Wrong type, variance mismatch, or unchecked optional.", "S-TYP-12";
    E006, Error, "Fallible result used without or or is.", "S-ERR-5";
    E007, Error, "Function path can end without return.", "S-SYN-7";
    E008, Error, "Not every enum choice is handled.", "S-CTL-6";
    E009, Error, "Whole numbers cannot use slash division.", "S-TYP-4";
    E010, Error, "Whole numbers and floats cannot mix.", "S-TYP-3";
    E012, Error, "Physical units do not match.", "S-TYP-29";
    E013, Error, "Packages form a circular import cycle.", "S-PKG-10";
    E014, Error, "Two imported packages share one name.", "S-PKG-7";
    E015, Error, "Package uses a capability it did not declare.", "S-PKG-27";
    E016, Error, "Tainted data reaches a sensitive sink.", "S-SEC-3";
    E017, Error, "Code quality gate limit is exceeded.", "S-CMP-2";
    E018, Error, "Mutation needs an allow_mutation decorator with reason.", "S-CMP-4";
    E019, Error, "Package exceeds its escape-hatch budget.", "S-CMP-5";
    E021, Error, "Retrying decorator requires idempotent on target function.", "S-DEC-7";
    E022, Error, "GPU kernel allocates, waits, recurses, or does IO.", "S-L3-5";
    E030, Error, "Feature needs a higher PRPL level.", "S-LVL-3";
    E031, Error, "skip or stop used outside a loop.", "S-CTL-9";
    E032, Error, "yield used outside a generator or loop value.", "S-CON-8";
    E033, Error, "Lockfile hash mismatch or stale frozen lock.", "S-PKG-17";
    E034, Error, "Top-level statement appears outside the entry file.", "S-PKG-4";
    E035, Error, "Likely secret found in source code.", "S-SEC-5";
    E036, Error, "Weak cryptographic algorithm is banned.", "S-SEC-5";
    E037, Error, "Book section title or kb.toml is missing.", "S-KB-5";
    E038, Error, "Invalid or duplicate doc page path.", "S-KB-1";
    E039, Error, "Doc page lacks title or exceeds 20 words.", "S-KB-2";
    E040, Error, "Statement coverage is below min_coverage.", "S-TST-5";
    E041, Error, "Mutation score is below minimum threshold.", "S-TST-6";
    E042, Error, "Two table test cases share one name.", "S-TST-7";
    E043, Error, "Test calls an API forbidden for its tier.", "S-TST-11";
    E044, Error, "Mutation exclusion needs a plain-English reason.", "S-TST-13";
    E045, Error, "Invalid section, key, or value in cluster.toml.", "S-SET-1";
    E046, Error, "Growable work runs outside mem.limit in zero-storage mode.", "S-MEM-20";
    E047, Error, "Board or ring lacks an explicit value type.", "S-MEM-14";
    E048, Error, "Ring element type does not have fixed size.", "S-MEM-22";
    E049, Error, "Package memory backend or zero-storage contract conflict.", "S-MEM-11";
    E050, Error, "Invalid package metadata, branch policy, or dirty tree.", "S-PKG-20";
    E051, Error, "Version bump is lower than compiler-proven breaking diff.", "S-PKG-20";
    E052, Error, "Dependency license violates package license allowance.", "S-PKG-26";
    E053, Error, "Invalid package freeze reason or MVS version conflict.", "S-PKG-15";
    E054, Error, "Duplicate or ambiguous function overload definition.", "S-FN-5";
    W001, Warning, "Default or expression hides a typed error.", "S-ERR-6";
    W002, Warning, "Program overrides a library memory backend hint.", "S-SET-4";
    W003, Warning, "Loop replaces an outer mutable list or record.", "S-MEM-23";
    W004, Warning, "Newer security fix exists above frozen package version.", "S-PKG-15";
    W005, Warning, "cap loop runs in order because parallel safety could not be proven.", "S-CON-3";
    W010, Warning, "Possible spelling error or forbidden term in source or docs.", "S-SPELL-1";
    F001, Fault, "Assertion condition evaluated to false.", "S-ERR-7";
    F002, Fault, "Signed or unsigned whole-number arithmetic overflowed.", "S-ERR-7";
    F003, Fault, "Index fell outside valid list or array bounds.", "S-ERR-7";
    F004, Fault, "Division or remainder by zero.", "S-ERR-7";
    F005, Fault, "Type limit check failed without as.", "S-ERR-7";
    F006, Fault, "Execution exceeded the mutation step limit.", "S-ERR-7";
    F007, Fault, "Test broke its tier boundary at run time.", "S-ERR-7";
    F008, Fault, "Memory ran out outside every memory boundary.", "S-ERR-7";
    F009, Fault, "Runtime array shapes did not match.", "S-ERR-7";
    F010, Fault, "Invalid regular expression or pattern limit exceeded.", "S-ERR-7";
    F011, Fault, "Platform sandbox or Landlock enforcement failed.", "S-ERR-7";
}
