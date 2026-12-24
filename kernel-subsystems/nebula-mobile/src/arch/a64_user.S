/* EL0 test programs. Position-independent; only touch their argument, their own stack and
 * the syscall ABI (x8 = number, x0/x1 = args, svc #0). */
.section .user.text, "ax"
.macro SYS n
    mov     x8, #\n
    svc     #0
.endm
.global u_hello
u_hello:
    sub     sp, sp, #16
    mov     x9, #0x1234
    str     x9, [sp]
    mov     x0, #1                      // standard output
    adr     x1, msg
    mov     x2, #(msg_end - msg)
    SYS     5
    ldr     x10, [sp]
    mov     x0, #42
    cmp     x10, x9
    b.eq    1f
    mov     x0, #1
1:  SYS     3
    b       .
.global u_read_kernel
u_read_kernel:          // x0 = kernel address
    ldr     x1, [x0]
    mov     x0, #99
    SYS     3
    b       .
.global u_write_text
u_write_text:
    adr     x0, u_write_text
    str     wzr, [x0]
    mov     x0, #99
    SYS     3
    b       .
.global u_peek_peer
u_peek_peer:            // x0 = another process's stack page
    ldr     x1, [x0]
    mov     x0, #99
    SYS     3
    b       .
.global u_exec_stack
u_exec_stack:
    sub     sp, sp, #16
    ldr     w9, =0xd65f03c0
    str     w9, [sp]
    mov     x10, sp
    br      x10
.ltorg
.global u_privileged
u_privileged:
    msr     daifset, #2
    mov     x0, #99
    SYS     3
    b       .
.global u_bad_ptr
u_bad_ptr:              // x0 = kernel address
    mov     x1, x0
    mov     x0, #1
    mov     x2, #16
    SYS     5
    cmn     x0, #14                     // -EFAULT
    mov     x0, #1
    b.eq    1f
    mov     x0, #2
1:  SYS     3
    b       .
.global u_spin
u_spin:                 // busy loop with no syscalls until preemption has moved time on
    SYS     4
    mov     x20, x0
1:  mov     x21, #0x10000
2:  subs    x21, x21, #1
    b.ne    2b
    SYS     4
    sub     x0, x0, x20
    cmp     x0, #5
    b.lo    1b
    mov     x0, #7
    SYS     3
    b       .
msg:
    .ascii  "  hello from user mode\n"
msg_end:
.balign 4
