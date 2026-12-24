//! Compare checked byte ranges with enumerated signed addresses.
use prpl_stdlib::array::{Array, ArrayError, DType, Layout, Transfer, WriteView};
use std::collections::BTreeSet;

#[test]
fn list_conversion_and_borrow_have_distinct_alias_contracts() {
    let mut list = vec![2_i32, 3, 5];
    let own = Array::from_list(&list, &[3]).unwrap();
    assert_eq!(own.transfer(), Transfer::Copied);
    assert_ne!(list.as_ptr(), own.storage().as_ptr());
    list[1] = 17;
    assert_eq!(own.storage(), [2, 3, 5]);
    let shared = Array::asarray(&list, &[1, 3]).unwrap();
    assert_eq!(shared.transfer(), Transfer::Shared);
    assert_eq!(list.as_ptr(), shared.storage().as_ptr());
    assert_eq!(shared.get(&[0, 1]), Ok(&17));
    assert_eq!(shared.layout().dtype(), DType::I32);
    assert_eq!(shared.layout().bytes(), 12);
    assert_eq!(
        Array::asarray(&list, &[2, 2]).unwrap_err(),
        ArrayError::Shape
    );
    assert_eq!(shared.get(&[0, 3]), Err(ArrayError::Bounds));
    assert_eq!(shared.get(&[0]), Err(ArrayError::Shape));
}

#[test]
fn reshape_keeps_an_offset_and_ignores_singleton_strides() {
    let layout = Layout::checked(DType::I32, 8, 8, &[2, 1, 3], &[12, -20, 4]).unwrap();
    let (a, t) = layout.reshape(&[3, -1]).unwrap();
    assert_eq!(t, Transfer::Shared);
    assert_eq!(a.offset(), 8);
    assert_eq!(a.strides(), [8, 4]);
    assert_eq!(a.shape(), [3, 2]);
    assert_eq!(a.take_index(-6), Ok(2));
    assert_eq!(a.take_index(-1), Ok(7));
    for bad in [6, -7, i64::MIN, i64::MAX] {
        assert_eq!(a.take_index(bad), Err(ArrayError::Bounds));
    }
    let (b, t) = layout.transpose(0, 2).unwrap().reshape(&[-1]).unwrap();
    assert_eq!(t, Transfer::Copied);
    assert_eq!(b.offset(), 0);
    assert_eq!(b.shape(), [6]);
    assert!(layout.reshape(&[-1, -1]).is_err());
    assert!(layout.reshape(&[-1, 0]).is_err());
    assert!(layout.reshape(&[4, -1]).is_err());
}

#[test]
fn slices_agree_with_enumerated_indices_in_both_directions() {
    let layout = Layout::dense(DType::I32, 7, &[7]).unwrap();
    for step in [-9_i64, -3, -2, -1, 1, 2, 3, 9] {
        let low = if step < 0 { -1 } else { 0 };
        for start in low..=low + 7 {
            for end in low..=low + 7 {
                let result = layout.slice(0, start, end, step).unwrap();
                let expected = std::iter::successors(Some(start), |&i| Some(i + step))
                    .take_while(|&i| if step < 0 { i > end } else { i < end })
                    .map(|i| usize::try_from(i).unwrap())
                    .collect::<Vec<_>>();
                assert_eq!(result.count(), expected.len());
                for (i, &index) in expected.iter().enumerate() {
                    assert_eq!(result.flat_index(i), Some(index));
                }
            }
        }
    }
    for step in [0, i64::MAX, i64::MIN] {
        assert!(layout.slice(0, 0, 1, step).is_err());
    }
    let empty = Layout::dense(DType::I64, 0, &[0, 4]).unwrap();
    assert_eq!(empty.slice(1, 3, -1, -1).unwrap().offset(), 0);
    assert!(empty.reshape(&[0, -1]).is_err());
}

#[test]
fn indexed_sum_matches_an_independent_materialized_tree() {
    use prpl_stdlib::builtins::tree_sum_indexed;
    let data: Vec<_> = (0..(4096 * 33 + 2))
        .map(|i| {
            let block = i / 4096;
            if i % 4096 == 0 {
                [1e16, 1.0, -1e16, 5.0, -2.0, 1e-16, -1e-16][block % 7]
            } else if i % 3 == 0 {
                1.0
            } else {
                -0.5
            }
        })
        .collect();
    for blocks in 0_usize..=33 {
        for n in [
            (4096 * blocks).saturating_sub(1),
            4096 * blocks,
            4096 * blocks + 1,
        ] {
            let mut rows: Vec<f64> = data[..n]
                .chunks(4096)
                .map(|row| row.iter().fold(0.0, |t, x| t + x))
                .collect();
            while rows.len() > 1 {
                rows = rows
                    .chunks(2)
                    .map(|pair| {
                        if pair.len() == 1 {
                            pair[0]
                        } else {
                            pair[0] + pair[1]
                        }
                    })
                    .collect();
            }
            let expected = rows.first().copied().unwrap_or(0.0);
            let mut visited = 0;
            let actual = tree_sum_indexed(n, |i| {
                assert_eq!(i, visited);
                visited += 1;
                data[i]
            });
            assert_eq!(visited, n);
            assert_eq!(expected.to_bits(), actual.to_bits(), "n={n}");
        }
    }
}

#[test]
fn generators_keep_exact_signed_endpoints_and_reject_unbounded_results() {
    use prpl_stdlib::array::{IntegerRange, Linspace};
    assert_eq!(
        IntegerRange::new(i64::MAX, i64::MIN, i64::MIN)
            .unwrap()
            .collect::<Vec<_>>(),
        [i64::MAX, -1]
    );
    assert_eq!(
        IntegerRange::new(i64::MIN, i64::MAX, i64::MAX)
            .unwrap()
            .collect::<Vec<_>>(),
        [i64::MIN, -1, i64::MAX - 1]
    );
    assert!(IntegerRange::new(i64::MIN, i64::MAX, 1).is_err());
    assert!(IntegerRange::new(0, 1, 0).is_err());
    assert!(Linspace::new(0.0, f64::INFINITY, 0, true).is_err());
    let values = Linspace::new(-0.0, 0.0, 3, true)
        .unwrap()
        .map(f64::to_bits)
        .collect::<Vec<_>>();
    assert_eq!(values[0], (-0.0f64).to_bits());
    assert_eq!(values[2], 0);
    let opposite = Linspace::new(-f64::MAX, f64::MAX, 3, true)
        .unwrap()
        .collect::<Vec<_>>();
    assert_eq!(opposite, [-f64::MAX, 0.0, f64::MAX]);
}

#[test]
fn transpose_reverse_and_row_broadcast_preserve_owner() {
    let input = [1_i32, 2, 3, 4, 5, 6];
    let array = Array::asarray(&input, &[2, 3]).unwrap();
    let transpose = array.transpose(0, 1).unwrap();
    assert_eq!(transpose.layout().shape(), [3, 2]);
    assert_eq!(transpose.layout().strides(), [4, 12]);
    let reversed = transpose.reverse(0).unwrap();
    assert_eq!(reversed.layout().offset(), 8);
    assert_eq!(reversed.layout().strides(), [-4, 12]);
    assert_eq!(reversed.storage().as_ptr(), input.as_ptr());
    let row = Array::asarray(&[10, 20], &[2]).unwrap();
    let repeated = row.broadcast_to(&[3, 2]).unwrap();
    assert_eq!(repeated.layout().strides(), [0, 4]);
    let result: Vec<_> = reversed
        .iter()
        .zip(repeated.iter())
        .map(|(x, y)| x + y)
        .collect();
    assert_eq!(result, [13, 26, 12, 25, 11, 24]);
    assert_eq!(row.broadcast_to(&[2, 3]).unwrap_err(), ArrayError::Shape);
}

#[test]
fn reverse_reaches_both_edges_but_cannot_cross_them() {
    let input = [2_i32, 3, 5];
    let array = Array::asarray(&input, &[3]).unwrap();
    let reversed = array.view(8, &[3], &[-4]).unwrap();
    assert_eq!(reversed.iter().copied().collect::<Vec<_>>(), [5, 3, 2]);
    for offset in [4, 12] {
        assert_eq!(
            array.view(offset, &[3], &[-4]).unwrap_err(),
            ArrayError::Bounds
        );
    }
    assert_eq!(
        array.view(2, &[1], &[4]).unwrap_err(),
        ArrayError::Alignment
    );
    assert_eq!(
        array.view(4, &[1], &[-2]).unwrap_err(),
        ArrayError::Alignment
    );
    assert_eq!(array.view(0, &[2], &[]).unwrap_err(), ArrayError::Shape);
    let empty = array.view(12, &[0, 3], &[12, -4]).unwrap();
    assert_eq!(empty.reverse(1).unwrap().iter().count(), 0);
    assert_eq!(empty.get(&[0, 0]), Err(ArrayError::Bounds));
    assert_eq!(array.view(16, &[0], &[-4]).unwrap_err(), ArrayError::Bounds);
}

#[test]
fn arithmetic_overflow_never_becomes_an_address() {
    for (offset, shape, step) in [
        (0, vec![usize::MAX, 2], vec![1, 1]),
        (0, vec![3], vec![i64::MAX]),
        (0, vec![1], vec![i64::MIN]),
        (1, vec![2], vec![i64::MAX]),
        (0, vec![2, 2], vec![-i64::MAX, -2]),
    ] {
        assert_eq!(
            Layout::checked(DType::U8, 2, offset, &shape, &step),
            Err(ArrayError::Overflow)
        );
    }
}

#[test]
fn reject_aliases_before_mutation_then_scatter_to_disjoint_positions() {
    let mut owner = [99_i16; 8];
    for steps in [[0, 2], [2, 2], [-2, 2]] {
        assert_eq!(
            WriteView::new(&mut owner, 4, &[2, 2], &steps).unwrap_err(),
            ArrayError::Overlap
        );
        assert_eq!(owner, [99; 8]);
    }
    let source = Array::asarray(&[1_i16, 2, 3, 4], &[2, 2]).unwrap();
    let mut dest = WriteView::new(&mut owner, 8, &[2, 2], &[-8, 4]).unwrap();
    assert_eq!(dest.set(&[2, 0], 7), Err(ArrayError::Bounds));
    assert_eq!(
        dest.assign(&Array::asarray(&[8_i16], &[1]).unwrap()),
        Err(ArrayError::Shape)
    );
    dest.assign(&source).unwrap();
    dest.set(&[0, 1], 6).unwrap();
    assert_eq!(owner, [3, 99, 4, 99, 1, 99, 6, 99]);
}

#[test]
fn exhaustive_small_layouts_never_accept_an_invalid_read_or_overlapping_write() {
    let mut owner = [0_u8; 7];
    for rows in 0..=3 {
        for cols in 0..=3 {
            for origin in 0..=7 {
                for a in -4..=4 {
                    for b in -4..=4 {
                        check_descriptor(&mut owner, [rows, cols], origin, [a, b]);
                    }
                }
            }
        }
    }
}

fn check_descriptor(owner: &mut [u8], shape: [usize; 2], origin: i64, steps: [i64; 2]) {
    let [rows, cols] = shape;
    let [a, b] = steps;
    let expected: Vec<_> = (0..rows)
        .flat_map(|x| {
            (0..cols).map(move |y| {
                origin + i64::try_from(x).unwrap() * a + i64::try_from(y).unwrap() * b
            })
        })
        .collect();
    let read = Layout::checked(DType::U8, owner.len(), origin, &shape, &steps);
    assert_eq!(read.is_ok(), expected.iter().all(|i| (0..7).contains(i)));
    let write = WriteView::new(owner, origin, &shape, &steps);
    if write.is_ok() {
        assert!(read.is_ok());
        assert_eq!(
            expected.iter().collect::<BTreeSet<_>>().len(),
            expected.len()
        );
    }
    if let Ok(layout) = read {
        for (i, &address) in expected.iter().enumerate() {
            assert_eq!(
                layout.index(&[i / cols, i % cols]),
                Ok(usize::try_from(address).unwrap())
            );
        }
    }
}
