//! An independent byte stream and malformed numeric header checks.
use prpl_stdlib::array::{DType, Layout, Npy};

#[test]
fn numpy_vector_and_reordered_foreign_fields() {
    let source = Layout::from_shape(DType::I32, &[2]).unwrap();
    let bytes = Npy::header(&source).unwrap();
    let dict = b"{'descr': '<i4', 'fortran_order': False, 'shape': (2,), }";
    assert_eq!(&bytes[..10], b"\x93NUMPY\x01\x00\x76\x00");
    assert_eq!(bytes.len(), 128);
    assert_eq!(&bytes[10..10 + dict.len()], dict);
    assert!(bytes[10 + dict.len()..127].iter().all(|&b| b == b' '));
    assert_eq!(bytes[127], b'\n');
    assert_eq!(Npy::prefix(&bytes[..10]), Ok(118));
    let decoded = Npy::parse(&bytes[10..], 8).unwrap();
    assert_eq!(decoded.layout, source);
    assert!(!decoded.big_endian);
    let foreign = Npy::parse(
        b"{\"shape\":(2,), 'descr': '>i4','fortran_order':False}\n",
        8,
    )
    .unwrap();
    assert_eq!(foreign.layout, source);
    assert!(foreign.big_endian);
}

#[test]
fn reject_objects_bad_lengths_and_invalid_shapes_before_allocation() {
    let header = b"{'descr':'<i4','fortran_order':False,'shape':(2,)}\n";
    for i in 0..header.len() {
        assert!(Npy::parse(&header[..i], 8).is_err());
    }
    for size in [0, 4, 7, 9, usize::MAX] {
        assert!(Npy::parse(header, size).is_err());
    }
    for dtype in ["|O", "|O8", "<u8", "<f2", "<c8", "O", "", ">u1", "<i8x"] {
        let text = format!("{{'descr':'{dtype}','fortran_order':False,'shape':(0,)}}\n");
        assert!(Npy::parse(text.as_bytes(), 0).is_err());
    }
    for shape in [
        "(0)",
        "(-1,)",
        "(00,)",
        "(0,,)",
        "(0,1,2,3,4,5,6,7,8)",
        "(0,9223372036854775807)",
        "(18446744073709551616,0)",
    ] {
        let text = format!("{{'descr':'<i4','fortran_order':False,'shape':{shape}}}\n");
        assert!(Npy::parse(text.as_bytes(), 0).is_err(), "{shape}");
    }
    assert!(Npy::parse(header, 8).is_ok());
}
