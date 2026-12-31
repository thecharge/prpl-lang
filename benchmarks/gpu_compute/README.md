# PRPL Tier-3 Real-Hardware GPU Compute Benchmarks

Opt-in smoke suite for PRPL `@gpu` kernels on real hardware. Supports NVIDIA CUDA, AMD ROCm, Apple Silicon Metal, and Modal T4.

## Usage

```sh
python3 scripts/verify_gpu_hardware.py --dry-run
python3 scripts/verify_gpu_hardware.py --provider cuda
python3 scripts/verify_gpu_hardware.py --provider modal
```
