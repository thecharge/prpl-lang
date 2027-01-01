use crate::array::DType;

#[test]
fn dtype_strides_cover_dense_zero_unknown_negative_and_overflow() {
    assert_eq!(
        DType::F32.strides(&[Some(2), Some(3), Some(4)]),
        Some(vec![Some(48), Some(16), Some(4)])
    );
    assert_eq!(DType::F32.strides(&[Some(2), Some(-1)]), None);
    assert_eq!(DType::I64.strides(&[Some(-3)]), None);
    assert_eq!(
        DType::F32.strides(&[Some(2), Some(0), Some(4)]),
        Some(vec![Some(0), Some(16), Some(4)])
    );
    assert_eq!(
        DType::F32.strides(&[Some(2), None, Some(4)]),
        Some(vec![None, Some(16), Some(4)])
    );
    assert_eq!(DType::F64.strides(&[Some(i64::MAX), Some(2)]), None);
}

#[test]
fn dtype_bytes_and_names_match_contract() {
    assert_eq!(DType::from_name("bool").map(DType::bytes), Some(1));
    assert_eq!(DType::from_name("i16").map(DType::bytes), Some(2));
    assert_eq!(DType::from_name("f32").map(DType::bytes), Some(4));
    assert_eq!(DType::from_name("f64").map(DType::bytes), Some(8));
    assert_eq!(DType::C128.bytes(), 16);
    assert_eq!(DType::from_name("unknown"), None);
}
