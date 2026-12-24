//! Exercise the grouped host path against the same numeric references used by C11.
use prpl_backend_gpu::group::{
    Device, Event, Failure, Job, Kernel, Limits, Precision, Provider, execute_host,
};
use prpl_stdlib::{
    TREE_REDUCE_BLOCK,
    builtins::merge_tree_leaves,
    fft::{Complex, transform},
    matmul_f64, tree_sum_f64,
};
use std::sync::atomic::{AtomicBool, Ordering};

const BUDGET: Limits = Limits {
    device: 1 << 20,
    staging: 1 << 18,
    output: 1 << 20,
};
const SAXPY: Job = Job {
    kernel: Kernel::Saxpy,
    precision: Precision::F32,
    units: 7,
    width: 1,
    input: 8,
    scratch: 0,
    pure: true,
};

#[test]
fn guarded_seven_elements_with_two_logical_workers() {
    let x = [0.0_f32, 1., 2., 3., 4., 5., 6.];
    let y = [1.0_f32, 2., 5., 10., 17., 26., 37.];
    let mut dst = [-5.0_f32; 9];
    let mut events = Vec::new();
    execute_host(
        SAXPY,
        2,
        BUDGET,
        &mut dst[1..8],
        &AtomicBool::new(false),
        |span, out, _| {
            for (i, p) in span.zip(out.iter_mut()) {
                *p = 2. * x[i] + y[i];
            }
            out.len()
        },
        |e| events.push(e),
    )
    .unwrap();
    assert_eq!(
        dst.map(f32::to_bits),
        [-5.0_f32, 1., 4., 9., 16., 25., 36., 49., -5.].map(f32::to_bits)
    );
    assert_eq!(
        events[2..],
        [
            Event::Submitted(Device(Provider::Cpu, 0), 0..4),
            Event::Submitted(Device(Provider::Cpu, 1), 4..7),
            Event::Completed(Device(Provider::Cpu, 1), 4..7, 12),
            Event::Completed(Device(Provider::Cpu, 0), 0..4, 16),
            Event::Committed(28),
        ]
    );
}

#[test]
fn matrix_chunks_obey_both_staging_and_scratch_limits() {
    let rows = (1..=11)
        .map(|i| vec![f64::from(i), 2., -3.])
        .collect::<Vec<_>>();
    let rhs = [vec![2., 3.], vec![1., 4.], vec![7., 5.]];
    let expected = matmul_f64(&rows, &rhs).unwrap().concat();
    let mut dst = [0.0_f64; 22];
    let job = Job {
        kernel: Kernel::Matrix,
        precision: Precision::F64,
        units: 11,
        width: 2,
        input: 72,
        scratch: 16,
        pure: true,
    };
    let mut occupied = [false; 2];
    let mut calls = [0; 2];
    execute_host(
        job,
        2,
        Limits {
            staging: 176,
            device: 384,
            ..BUDGET
        },
        &mut dst,
        &AtomicBool::new(false),
        |span, out, scratch| {
            assert_eq!(scratch.len(), 32);
            for (r, row) in span.zip(out.chunks_exact_mut(2)) {
                for (col, value) in row.iter_mut().enumerate() {
                    *value = rows[r].iter().zip(&rhs).map(|(x, b)| x * b[col]).sum();
                }
            }
            out.len()
        },
        |event| match event {
            Event::Reserved(_, w) => assert_eq!(
                (w.units, w.input, w.output, w.scratch, w.staging),
                (2, 144, 32, 32, 176)
            ),
            Event::Submitted(id, span) => {
                let i = usize::try_from(id.1).unwrap();
                assert!(!occupied[i] && span.len() <= 2);
                occupied[i] = true;
                calls[i] += 1;
            }
            Event::Completed(id, _, _) => occupied[usize::try_from(id.1).unwrap()] = false,
            _ => (),
        },
    )
    .unwrap();
    assert_eq!(calls, [3, 3]);
    assert_eq!(occupied, [false, false]);
    assert_eq!(dst.as_slice(), expected.as_slice());
}

#[test]
fn fft_batches_are_whole_even_when_second_worker_finishes_first() {
    let job = Job {
        kernel: Kernel::Fft,
        precision: Precision::F64,
        units: 5,
        width: 8,
        input: 64,
        scratch: 0,
        pure: true,
    };
    let mut dst = [0.0_f64; 40];
    let mut order = Vec::new();
    execute_host(
        job,
        2,
        BUDGET,
        &mut dst,
        &AtomicBool::new(false),
        |span, out, _| {
            for (batch, bins) in span.zip(out.chunks_exact_mut(8)) {
                let mut signal = [Complex::default(); 4];
                signal[1].real = f64::from(u32::try_from(batch + 1).unwrap());
                assert!(transform(&mut signal, false));
                for (z, pair) in signal.iter().zip(bins.chunks_exact_mut(2)) {
                    pair.copy_from_slice(&[z.real, z.imag]);
                }
            }
            out.len()
        },
        |event| {
            if let Event::Completed(_, span, _) = event {
                order.push(span);
            }
        },
    )
    .unwrap();
    assert_eq!(order, [3..5, 0..3]);
    for (n, row) in (1..=5).zip(dst.chunks_exact(8)) {
        let v = f64::from(n);
        for (got, want) in row.iter().zip([v, 0., 0., -v, -v, 0., 0., v]) {
            assert!((got - want).abs() < 1e-12);
        }
    }
}

#[test]
fn cancellation_sensitive_leaf_order_is_independent_of_workers() {
    let mut input = vec![0.0; TREE_REDUCE_BLOCK * 6 + 1];
    for (block, first) in input
        .chunks_mut(TREE_REDUCE_BLOCK)
        .zip([1e16, 1., -1e16, 1., 3., 4., 5.])
    {
        block[0] = first;
    }
    let job = Job {
        kernel: Kernel::Reduction,
        precision: Precision::F64,
        units: 7,
        width: 1,
        input: 8 * TREE_REDUCE_BLOCK,
        scratch: 0,
        pure: true,
    };
    for workers in [1, 2, 3, 7, 9] {
        let mut leaves = [0.0_f64; 7];
        execute_host(
            job,
            workers,
            BUDGET,
            &mut leaves,
            &AtomicBool::new(false),
            |span, out, _| {
                for (index, value) in span.zip(out.iter_mut()) {
                    let start = index * TREE_REDUCE_BLOCK;
                    *value = input[start..input.len().min(start + TREE_REDUCE_BLOCK)]
                        .iter()
                        .sum();
                }
                out.len()
            },
            drop,
        )
        .unwrap();
        assert_eq!(merge_tree_leaves(&leaves).to_bits(), 12.0_f64.to_bits());
        assert_eq!(
            merge_tree_leaves(&leaves).to_bits(),
            tree_sum_f64(&input).to_bits()
        );
    }
}

#[test]
fn short_writes_cancellation_and_panics_never_commit() {
    let mut out = [42.0_f32; 7];
    for failure in [
        Failure::Short(Device(Provider::Cpu, 1)),
        Failure::Cancelled,
        Failure::Lost(Device(Provider::Cpu, 1)),
    ] {
        let stop = AtomicBool::new(false);
        let result = execute_host(
            SAXPY,
            2,
            BUDGET,
            &mut out,
            &stop,
            |span, chunk, _| {
                chunk.fill(1.0);
                if span.start == 4 {
                    match failure {
                        Failure::Short(_) => return 0,
                        Failure::Lost(_) => panic!("injected worker failure"),
                        _ => stop.store(true, Ordering::Release),
                    }
                }
                chunk.len()
            },
            drop,
        );
        assert_eq!(result, Err(failure));
        assert_eq!(out.map(f32::to_bits), [42.0_f32.to_bits(); 7]);
    }
}
