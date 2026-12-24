//! Run the recursive interpreter with a known stack, independent of the host's calling thread.
use super::{BTreeMap, Cow, Program, Value, VmConfig, VmOutcome, execute_program};

type Outcome = (VmOutcome, BTreeMap<String, Value>);

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn execute<'a>(
    program: Cow<'_, Program>,
    cfg: &'a VmConfig,
    output: Option<&'a mut (dyn std::io::Write + Send)>,
) -> Outcome {
    std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .name("prpl-vm".into())
            .stack_size(prpl_constants::memory::VM_STACK_BYTES)
            .spawn_scoped(scope, move || {
                execute_program(
                    program,
                    cfg,
                    output.map(|sink| sink as &mut dyn std::io::Write),
                )
            });
        let Ok(worker) = worker else {
            let fault = super::VmFault::new(prpl_diag::code::F008, 1, prpl_diag::runtime::VM_STACK);
            return (super::Vm::new(cfg).fault_outcome(fault), BTreeMap::new());
        };
        match worker.join() {
            Ok(outcome) => outcome,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    })
}

#[cfg(target_arch = "wasm32")]
pub(super) fn execute<'a>(
    program: Cow<'_, Program>,
    cfg: &'a VmConfig,
    output: Option<&'a mut (dyn std::io::Write + Send)>,
) -> Outcome {
    execute_program(
        program,
        cfg,
        output.map(|sink| sink as &mut dyn std::io::Write),
    )
}
