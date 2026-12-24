/* PL0 test programs (r7 = syscall number, r0/r1 = args, svc #0). */
.syntax unified
.arch armv7-a
.arm
.section .user.text, "ax"
.macro SYS n
    mov     r7, #\n
    svc     #0
.endm
msg:
    .ascii  "  hello from user mode\n"
.equ MSG_LEN, . - msg
.balign 4
.global u_hello
u_hello:
    sub     sp, sp, #16
    movw    r4, #0x1234
    str     r4, [sp]
    mov     r0, #1
    adr     r1, msg
    ldr     r2, =MSG_LEN
    SYS     5
    ldr     r5, [sp]
    mov     r0, #42
    cmp     r5, r4
    movne   r0, #1
    SYS     3
    b       .
.global u_read_kernel
u_read_kernel:
    ldr     r1, [r0]
    mov     r0, #99
    SYS     3
    b       .
.global u_write_text
u_write_text:
    adr     r0, u_write_text
    mov     r1, #0
    str     r1, [r0]
    mov     r0, #99
    SYS     3
    b       .
.global u_peek_peer
u_peek_peer:
    ldr     r1, [r0]
    mov     r0, #99
    SYS     3
    b       .
.global u_exec_stack
u_exec_stack:
    sub     sp, sp, #16
    movw    r4, #0xff1e
    movt    r4, #0xe12f                 // bx lr
    str     r4, [sp]
    mov     r5, sp
    bx      r5
.global u_privileged
u_privileged:
    mrc     p15, 0, r0, c1, c0, 0
    mov     r0, #99
    SYS     3
    b       .
.global u_bad_ptr
u_bad_ptr:
    mov     r1, r0
    mov     r0, #1
    mov     r2, #16
    SYS     5
    cmn     r0, #14
    moveq   r0, #1
    movne   r0, #2
    SYS     3
    b       .
.global u_spin
u_spin:
    SYS     4
    mov     r4, r0
1:  mov     r5, #0x10000
2:  subs    r5, r5, #1
    bne     2b
    SYS     4
    sub     r0, r0, r4
    cmp     r0, #5
    blo     1b
    mov     r0, #7
    SYS     3
    b       .
.ltorg
