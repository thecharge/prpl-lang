/* A polling application entered after both RAM segments have been loaded. */
.option push
.option norelax
.option norvc
.section .vectors,"ax",@progbits
.balign 256
.globl vector_base
vector_base:
    .rept 32
        j unexpected
    .endr
.section .text.reset,"ax",@progbits
.globl reset
reset:
    csrci mstatus, 8
    la sp, __stack_top
.globl stack_ready
stack_ready:
    la gp, __global_pointer$
    la t0, vector_base
    ori t0, t0, 1
    csrw mtvec, t0
    la a0, __bss_start
    la a1, __bss_end
1:
    bgeu a0, a1, 2f
    sw zero, 0(a0)
    addi a0, a0, 4
    j 1b
2:
    call prpl_embedded_run
.globl halt
halt:
    j halt
.globl unexpected
unexpected:
    j unexpected
.option pop
