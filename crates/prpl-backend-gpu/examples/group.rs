//! Two explicit host workers. Run with cargo run -p prpl-backend-gpu --example group.
use prpl_backend_gpu::group::{
    Failure, HostGroup, Job, Kernel, Limits, Precision, Provider, Select, execute_host,
};
use std::sync::atomic::AtomicBool;

fn launch(second: usize, output: &mut [f32]) -> Result<(), Failure> {
    let x = [0.0_f32, 1., 2., 3., 4., 5., 6.];
    let y = [1.0_f32, 2., 5., 10., 17., 26., 37.];
    let job = Job {
        kernel: Kernel::Saxpy,
        precision: Precision::F32,
        units: x.len(),
        width: 1,
        input: 8,
        scratch: 0,
        pure: true,
    };
    let limits = Limits {
        device: 96,
        staging: 48,
        output: 28,
    };
    let selected = [
        Select::Ordinal(Provider::Cpu, 0),
        Select::Ordinal(Provider::Cpu, second),
    ];
    execute_host(
        job,
        HostGroup::explicit(2, &selected),
        limits,
        output,
        &AtomicBool::new(false),
        |range, dst, _| {
            for (i, p) in range.zip(dst.iter_mut()) {
                *p = 2. * x[i] + y[i];
            }
            dst.len()
        },
        |event| println!("{event:?}"),
    )
}

fn main() -> Result<(), Failure> {
    let mut output = [-1.0_f32; 7];
    let error = launch(2, &mut output);
    assert_eq!(
        error,
        Err(Failure::Missing(Select::Ordinal(Provider::Cpu, 2)))
    );
    assert_eq!(output.map(f32::to_bits), [(-1.0_f32).to_bits(); 7]);
    launch(1, &mut output)?;
    println!("{output:?}");
    let roots = output.map(f32::sqrt);
    assert_eq!(
        roots.map(f32::to_bits),
        [1.0_f32, 2., 3., 4., 5., 6., 7.].map(f32::to_bits)
    );
    println!("{roots:?}");
    Ok(())
}
