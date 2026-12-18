//! Corrupt one field of a generated compute module, then validate the original again.
use prpl_backend_gpu::{GpuKernelSpec, emit_spirv_words, validate_spirv_words};
use rspirv::spirv::Op;

fn module() -> Vec<u32> {
    emit_spirv_words(&GpuKernelSpec::saxpy_f32("update", 32)).unwrap()
}

fn offset(words: &[u32], op: Op) -> usize {
    let mut index = 5;
    while index < words.len() {
        let header = words[index];
        if header & 0xffff == op as u32 {
            return index;
        }
        let count = (header >> 16) as usize;
        assert!(count > 0);
        index += count;
    }
    panic!("missing {op:?}");
}

#[test]
fn header_checks_both_version_components_and_reserved_words() {
    let mut words = module();
    for version in [0x0001_0000, 0x0001_0600] {
        words[1] = version;
        validate_spirv_words(&words).unwrap();
    }
    for (index, value, message) in [
        (0, 0, "invalid SPIR-V magic header"),
        (1, 0x0002_0000, "unsupported SPIR-V version 2.0"),
        (1, 0x0001_0700, "unsupported SPIR-V version 1.7"),
        (3, 0, "SPIR-V ID bound must be non-zero"),
        (4, 1, "SPIR-V reserved schema word must be 0"),
    ] {
        let mut bad = words.clone();
        bad[index] = value;
        assert_eq!(validate_spirv_words(&bad).unwrap_err(), message);
    }
    assert_eq!(
        validate_spirv_words(&words[..4]).unwrap_err(),
        "invalid SPIR-V magic header"
    );
    assert_eq!(
        validate_spirv_words(&words[..5]).unwrap_err(),
        "SPIR-V module missing required capability/model/entry/function ops"
    );
    validate_spirv_words(&words).unwrap();
}

#[test]
fn malformed_instructions_report_their_exact_word_offset() {
    let words = module();
    let at = offset(&words, Op::Function);
    for count in [0, 0xffff] {
        let mut bad = words.clone();
        bad[at] = (count << 16) | Op::Function as u32;
        assert_eq!(
            validate_spirv_words(&bad).unwrap_err(),
            format!("malformed SPIR-V instruction at word {at}")
        );
    }
    validate_spirv_words(&words).unwrap();
}

#[test]
fn function_references_require_complete_operands_and_valid_ids() {
    let words = module();
    for (op, index, min, error) in [
        (Op::Function, 2, 5, "invalid OpFunction result ID"),
        (Op::EntryPoint, 2, 4, "invalid OpEntryPoint function ID"),
        (
            Op::ExecutionMode,
            1,
            3,
            "invalid OpExecutionMode entry-point ID",
        ),
    ] {
        let at = offset(&words, op);
        for id in [0, words[3]] {
            let mut bad = words.clone();
            bad[at + index] = id;
            assert_eq!(validate_spirv_words(&bad).unwrap_err(), error);
        }
        let mut short = words.clone();
        short[at] = ((min - 1) << 16) | op as u32;
        assert_eq!(validate_spirv_words(&short).unwrap_err(), error);
    }
    validate_spirv_words(&words).unwrap();
}
