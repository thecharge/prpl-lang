#!/usr/bin/env bash
# Run inside the offline image with the Mesa software ICD and validated SPIR-V.
set -euo pipefail
cc=(clang-16 -std=c11 -O2 -Wall -Wextra -Werror -Wconversion -I/vk /vk/prpl_vk.c)
"${cc[@]}" /runner.c -lvulkan -o ./vk_run
./vk_run --devices >&2
wrap=()
for symbol in CreateBuffer DestroyBuffer AllocateMemory FreeMemory CreateFence DestroyFence QueueSubmit WaitForFences; do
    wrap+=("-Wl,--wrap=vk$symbol")
done
"${cc[@]}" -g -fsanitize=address,undefined -fno-sanitize-recover=all -no-pie \
    /lifecycle.c "${wrap[@]}" -lvulkan -o ./lifecycle
./lifecycle >&2
./vk_run /spv/affine_step.spv affine_step 16
echo ---SAXPY---
./vk_run /spv/saxpy.spv saxpy 16 saxpy_f32 2.0
