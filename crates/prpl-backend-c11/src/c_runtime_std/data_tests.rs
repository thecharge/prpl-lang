use super::*;

#[test]
fn emit_selects_data_sci_gpu_and_frame_sections() {
    let mut none = String::new();
    emit(&mut none, StdRuntimeFeatures::from_bits(0));
    assert!(none.is_empty());

    let mut base = String::new();
    emit(
        &mut base,
        StdRuntimeFeatures::from_bits(StdRuntimeFeatures::DATA),
    );
    assert!(!base.is_empty());
    assert!(!base.contains(SCI_DATA));
    assert!(!base.contains(GPU_DATA));

    for flag in [
        StdRuntimeFeatures::SCI,
        StdRuntimeFeatures::INTEGRATE,
        StdRuntimeFeatures::OPTIMIZE,
    ] {
        let mut sci = String::new();
        emit(
            &mut sci,
            StdRuntimeFeatures::from_bits(StdRuntimeFeatures::DATA | flag),
        );
        assert!(sci.contains(SCI_DATA), "flag {flag}");
        assert!(!sci.contains(GPU_DATA), "flag {flag}");
    }

    let mut gpu = String::new();
    emit(
        &mut gpu,
        StdRuntimeFeatures::from_bits(StdRuntimeFeatures::DATA | StdRuntimeFeatures::GPU),
    );
    assert!(gpu.contains(GPU_DATA));
    assert!(!gpu.contains(SCI_DATA));

    for flag in [StdRuntimeFeatures::FRAME, StdRuntimeFeatures::PLOT] {
        let mut fr = String::new();
        emit(&mut fr, StdRuntimeFeatures::from_bits(flag));
        assert_eq!(fr, PRPL_VAL_RUNTIME_PART4A, "flag {flag}");
    }
}
