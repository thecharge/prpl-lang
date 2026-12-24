/* WCH polling fixtures. Interrupts stay masked. The V003 puts the reset
 * jump in slot zero. The V307 uses a separate D8C handler table. */
.section .vectors,"ax",@progbits
.globl _start
.option push
.option norvc
.option norelax
_start:
    j reset
#ifdef PRPL_CH32V307
    .balign 64
.globl vector_base
vector_base:
    .word _start, 0, halt, halt
    .word 0, halt, 0, 0
    .word halt, halt, 0, 0
    .word halt, 0, halt, 0
    .rept 48
        .word halt
    .endr
    .word 0
    .rept 39
        .word halt
    .endr
#else
    .word 0, halt, halt
    .zero 32
    .word halt, 0, halt, 0
    .rept 23
        .word halt
    .endr
#endif

.section .text.reset,"ax",@progbits
.balign 4
.globl reset
reset:
    la sp, __stack_top
.globl stack_ready
stack_ready:
    la gp, __global_pointer$
#ifdef PRPL_CH32V307
    la t0, vector_base
#else
    la t0, _start
#endif
    ori t0, t0, 3
    csrw mtvec, t0
    la a0, __data_load
    la a1, __data_start
    la a2, __data_end
1:
    bgeu a1, a2, 2f
    lw t0, 0(a0)
    sw t0, 0(a1)
    addi a0, a0, 4
    addi a1, a1, 4
    j 1b
2:
    la a1, __bss_start
    la a2, __bss_end
3:
    bgeu a1, a2, 4f
    sw zero, 0(a1)
    addi a1, a1, 4
    j 3b
4:
    call prpl_embedded_run
.globl halt
halt:
    j halt
.option pop
