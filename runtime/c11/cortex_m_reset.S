/* Reset for the freestanding integer-only lessons. Use the reset clock.
 * Firmware vectors are generated for the selected part. No peripheral setup. */
.syntax unified
.thumb
.section .text.reset,"ax",%progbits
.balign 4
.global reset
.type reset,%function
.thumb_func
reset:
    cpsid i
    ldr r0, =__data_load
    ldr r1, =__data_start
    ldr r2, =__data_end
1:
    cmp r1, r2
    bhs 2f
    ldr r3, [r0]
    str r3, [r1]
    adds r0, #4
    adds r1, #4
    b 1b
2:
    ldr r1, =__bss_start
    ldr r2, =__bss_end
    movs r3, #0
3:
    cmp r1, r2
    bhs 4f
    str r3, [r1]
    adds r1, #4
    b 3b
4:
    bl prpl_embedded_run
.global finished
finished:
    b finished
.size reset, .-reset

.global halt
.type halt,%function
.thumb_func
halt:
    b halt
.size halt, .-halt
