# Portable shader results

Run these commands after building the CLI and the local toolchain image.
Use the [walkthrough](../../../docs/guides/gpu-and-embedded.md) for individual outputs.

```bash
cargo test --locked -p prpl-backend-gpu
cargo test --locked -p prpl-cli --test cli_p1_e2e cli_build_gpu_backend_and_reject_unknown_backend
uv run --no-project --with nvidia-cuda-nvcc-cu12==12.6.85 python -B tests/hooks/test_gpu_artifacts.py target/debug/prpl
node web/test_gpu_kernels.mjs target/debug/prpl
```

## PTX and diagnostics

The original CLI accepted `--arch sm_70`, announced 8.0 and wrote 7.0 for sm_52.
The facade emitted 8.0 for sm_80. The [target selection](../../../crates/prpl-backend-gpu/src/ptx.rs) now owns both pairs.
Standalone and facade output match byte for byte. The default retains standalone 7.0 for sm_52.
Choose `--arch sm_80` for 8.0. An unknown architecture or a PTX architecture supplied to WGSL leaves existing output intact.

[NVIDIA PTX](https://docs.nvidia.com/cuda/archive/12.6.3/parallel-thread-execution/index.html) assembly exposed register collisions missed by substring checks.
The original SAXPY module shadowed three special register names. NVIDIA ptxas 12.6.85 rejected the three reads.
Fresh local register names fixed both targets. The affine kernel also checks addition overflow after the multiply check.
The [artifact tests](../../../tests/hooks/test_gpu_artifacts.py) assembled all six combinations of two targets and three kernels.
They verified the reported entry, byte count and target against the output.
The four tests passed, including E022 at the print statement, unsupported function and unsupported literal scale.

## Software execution

All 11 GPU backend tests and the CLI build test passed.
The independent SPIR-V validator rejected a truncated module and accepted the repaired Vulkan 1.1 fixture.
Mesa Lavapipe executed the affine and SAXPY fixtures in the toolchain container.
Each returned all 16 expected values. The VM supplied the comparison.
The container image ID was `sha256:79d0108d59535addd5bbea5dbed4c8c19a78dc4a7dc88748cc4ca041188e3f32`.

The [browser test](../../../web/test_gpu_kernels.mjs) used Chromium with Google SwiftShader and a true fallback flag.
It bound a four-byte uniform for SAXPY, then two storage buffers. Multiply used only the two buffers.
Each element occupied four bytes. Both shaders passed lengths 0, 1, 63, 64, 65, 127, 128 and 129.
The zero case reserved one element and dispatched zero groups.
The other cases checked every output plus 64 guards beyond the bound range. All input elements stayed unchanged.
See [WebGPU](https://www.w3.org/TR/webgpu/) for buffer bindings and readback.

No physical GPU ran these tests. Generated CUDA binaries establish assembly only.
Device arithmetic overflow, driver loading, lifetime and performance still need real device evidence.

## Native Vulkan ownership and cancellation

The [C11 adapter](../../../runtime/vulkan/prpl_vk.h) runs validated affine and SAXPY modules.
Run `cargo test --locked -p prpl-backend-gpu --test gpu_spirv_ptx -- --nocapture`.
The [offline gate](../../../scripts/verify_vulkan.sh) validates both modules and runs the consumer under Mesa Lavapipe.
Both 16-element outputs matched the VM. The separate 65-element test checked every input and output and a trailing guard.
The [language test](../../../tests/hooks/test_vulkan_dispatch.py) also runs the adapter through `gpu.dispatch`.
It compiles generated C with `-DPRPL_ENABLE_VULKAN -Iruntime/vulkan runtime/vulkan/prpl_vk.c -lvulkan`.
The three ASan and UBSan tests passed with both optional CUDA and Vulkan paths compiled in.
Selecting `vulkan` reported llvmpipe type 4, uploaded 24 bytes and downloaded 12 for three floats.
SAXPY followed by multiplication updated 65 entries while preserving entry 66. A zero count preserved the entire list.
An unavailable driver and aliased arrays raised F002. Automatic dispatch remained on CPU with an explicit reason.
All five CUDA driver-double tests passed again after sharing the float staging code.
The default native build and VM still require CPU dispatch. No physical GPU ran these tests.

- 18.7. The [runner](../../../scripts/run_vulkan_compute.c) exposes `--devices`. It reported llvmpipe (LLVM 20.1.2, 256 bits), CPU type 4, vendor and device IDs `00010005:00000000`, raw driver version 104865800 and an available compute queue.
  The device UUID was `6d65736132352e322e382d3075627500`. The driver UUID was `6c6c766d706970655555494400000000`.
  Use the [driver's raw version](https://docs.vulkan.org/refpages/latest/refpages/source/VkPhysicalDeviceProperties.html) and [identity fields](https://docs.vulkan.org/refpages/latest/refpages/source/VkPhysicalDeviceIDProperties.html). The device ID describes the implementation, without inferring any physical GPU model.
- 18.9. Each session limits storage allocations by the driver's memory requirements. The budget excludes pipeline and driver bookkeeping.
  A budget one byte below the measured pair rejected 65 elements and accepted one. Two owners then ran concurrently.
  Injecting allocation failure on the second buffer released the first. Queue rejection and a successful retry followed.
- 18.10. A successful retain keeps both borrowed ranges stable through the [completion fence](https://docs.vulkan.org/refpages/latest/refpages/source/vkWaitForFences.html).
  This is an ownership lease for staged copies. It provides no OS page lock or direct host DMA.
- 18.11 and 18.17. Compare the module bytes, entry, precision, compiler build, device identity, architecture, driver and firmware before pipeline reuse.
  Each changed device identifier rejected launch. Changing compiler or firmware rebuilt the pipeline.
  A changed target invalidated the last completed count even after restoring the old identity.
  Firmware IDs were injected test values. Missing firmware disables reuse. No physical driver installation or firmware change occurred.
- 18.12. Cancellation suppresses publication and drains the command before [freeing its buffers](https://docs.vulkan.org/refpages/latest/refpages/source/vkFreeMemory.html).
  The [sanitized test](../../../tests/hooks/vulkan_lifecycle.c) intercepted allocation, release, queue and fence calls.
  A simulated timeout held two buffers, two allocations, one fence and one lease. Retrying drained everything without publishing.
  Closing a busy session also recovered on retry. The first owner balanced 15 leases. No tracked object remained.

## Host dispatch

The [dispatch example](../../../tests/language/gpu_dispatch.prpl) requests three iterations.
The [guide](../../../docs/guides/gpu-and-embedded.md) reproduces the automatic result on this machine.

```text
auto cpu 3 no device runtime linked
[12.0, 24.0, 36.0]
```

The VM, default C11, optimized C11 and LLVM paths all printed this result without a device timing.
An explicit CPU request returned the same numbers with an empty reason.
CUDA, HIP, Vulkan, WebGPU and an unknown name all failed with F002 on line 12.
A printing argument stayed silent for every rejected request and a negative count.
The initial native diagnostic reported line zero. PIR now retains the call line through lowering and emission.

All five artifact tests passed. They also reject a second affine input, integer array multiplication and ambiguous input buffers.
The 11 GPU backend tests passed again. The 605-file site rebuilt without broken links.
All eight executable catalog tests passed after moving the precision section out of the built-in function list.
The browser repeated the two software kernels and all 816 scalar cases.
These results close 18.8, 18.16 and 31.19. Device enumeration remains separate.

## 26.3, 27.2, 27.3 and 27.5 · Shared module layout and HIP code generation

The [shared argument list](../../../crates/prpl-backend-gpu/src/arguments.rs) drives PTX, HIP and the aligned host packer.
The first object check exposed a 20-byte affine payload inside 24 bytes of aligned storage. The packer now returns only occupied bytes.
Rust tests cover padding, the last disjoint address, overlap, null pointers, alignment, address overflow and missing or extra multipliers.
The [HIP checks](../../../tests/hooks/test_hip_artifacts.py) emitted three verified kernels for gfx90a and gfx1100 with Ubuntu Clang and LLD 18.1.3.
Both targets exposed the expected arguments, 64-thread workgroups, separate multiply and add instructions, and integer traps.
Printing inside a kernel and selecting an unknown target failed. A valid kernel compiled afterward.

The GPU crate tests and clippy passed. NVIDIA ptxas 12.6.85 assembled all six matching sm_52 and sm_80 cases.
These checks qualify generated objects and host packing only. No driver loaded them or executed a kernel on hardware.

## 26.1 · Linux CUDA driver discovery

The [C11 loader](../../../crates/prpl-backend-c11/c_src/gpu_cuda.c) resolves 20 Driver API symbols only with `PRPL_ENABLE_CUDA` on glibc Linux.
The [five loader checks](../../../tests/hooks/test_cuda_loader.py) passed under ASan and UBSan with the [local double](../../../tests/hooks/cuda_driver.c).
An invalid library, missing exports, failed initialization, driver 10.2, zero devices and compute 5.0 failed before launch.
The simulated 12.6 driver returned three values and 24 upload bytes, 12 download bytes and a synthetic event duration.
Auto used the CPU without opening a driver. The double checked 65 active elements, a preserved sentinel and alias rejection.

With the driver resident, a [retry test](../../../tests/hooks/cuda_retry.c) rejected a mismatched entry.
Allocation, launch and download failures preserved the destination. Each retry succeeded in the same process, with final resource counts at zero.
All five shader tests passed with ptxas 12.6.85, including default builds without the optional loader.
The double cannot validate real PTX execution, transfer ordering on a device, stream ownership or timing. Those tasks stay open.
