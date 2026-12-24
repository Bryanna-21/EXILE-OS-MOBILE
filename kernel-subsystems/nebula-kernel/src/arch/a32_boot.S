/* Nebula Mobile ARMv7-A entry + vectors. SPDX-License-Identifier: Apache-2.0
 * Trap frame (72 bytes): sp_usr, lr_usr, r0..r12, lr_svc, pc, cpsr. */
.syntax unified
.arch armv7-a
.arch_extension virt
.arm
.section .text.boot, "ax"
.global _start
_start:
    .rept 8
    mov     r0, r0
    .endr
    b       primary_entry
    .word   0x016f2818                  // zImage magic
    .word   0                           // start
    .word   __file_size                 // end of the file: appended DTBs start here
    .word   0x04030201                  // little-endian
primary_entry:
    cpsid   aif
    mov     r4, r2                      // DTB pointer (Linux ARM boot protocol)
    adr     r0, _start                  // Not position independent: park if the loader
    ldr     r1, =_start                 // put us anywhere but the link address.
    cmp     r0, r1
    bne     4f
    mrs     r0, cpsr
    and     r0, r0, #0x1f
    cmp     r0, #0x1a                   // HYP mode?
    bne     1f
    mov     r0, #0
    mcr     p15, 4, r0, c1, c1, 0       // HCR
    mcr     p15, 4, r0, c1, c1, 2       // HCPTR
    mcr     p15, 4, r0, c1, c1, 3       // HSTR
    mcrr    p15, 4, r0, r0, c14         // CNTVOFF
    mrc     p15, 4, r0, c14, c1, 0      // CNTHCTL: PL1 timer access
    orr     r0, r0, #3
    mcr     p15, 4, r0, c14, c1, 0
    mrc     p15, 0, r0, c0, c0, 0       // VPIDR/VMPIDR are unknown after reset
    mcr     p15, 4, r0, c0, c0, 0
    mrc     p15, 0, r0, c0, c0, 5
    mcr     p15, 4, r0, c0, c0, 5
    ldr     r0, =0x1d3                  // SVC, A I F masked
    msr     spsr_cxsf, r0
    adr     r0, 1f
    msr     elr_hyp, r0
    eret
1:  cps     #0x13
    mrc     p15, 0, r0, c1, c0, 0       // SCTLR: MMU, caches, high vectors, TRE, AFE, TE off
    ldr     r1, =0x70183007             // M A C I V WXN UWXN TRE AFE TE
    bic     r0, r0, r1
    mcr     p15, 0, r0, c1, c0, 0
    mov     r0, #0
    mcr     p15, 0, r0, c1, c0, 2       // CPACR: no VFP/NEON
    mcr     p15, 0, r0, c14, c1, 0      // CNTKCTL: no PL0 timer access
    mcr     p15, 0, r0, c14, c3, 1      // CNTV_CTL: stop any timer firmware left running
    mcr     p15, 0, r0, c13, c0, 2      // TPIDRURW
    mcr     p15, 0, r0, c13, c0, 3      // TPIDRURO
    isb
    ldr     r1, =__bss_start
    ldr     r2, =__bss_end
2:  cmp     r1, r2
    strlo   r0, [r1], #4
    blo     2b
    dsb
    mrc     p15, 0, r3, c0, c0, 1       // CTR.DminLine
    ubfx    r3, r3, #16, #4
    mov     r5, #4
    lsl     r5, r5, r3
    ldr     r1, =__bss_start
3:  mcr     p15, 0, r1, c7, c6, 1       // DCIMVAC: no stale lines over BSS
    add     r1, r1, r5
    cmp     r1, r2
    blo     3b
    dsb
    ldr     sp, =__boot_stack_top
    ldr     r0, =nebula_vectors
    mcr     p15, 0, r0, c12, c0, 0      // VBAR
    isb
    mov     r0, r4
    bl      kmain
4:  wfi
    b       4b
.ltorg

.macro ENTRY kind, adjust
    sub     lr, lr, #\adjust
    srsdb   sp!, #0x13                  // push lr, spsr on the SVC stack
    cps     #0x13
    push    {r0-r12, lr}
    mov     r1, #\kind
    b       trap_common
.endm

.section .text.vectors, "ax"
.balign 32
.global nebula_vectors
nebula_vectors:
    b       .
    b       v_und
    b       v_svc
    b       v_pabt
    b       v_dabt
    b       .
    b       v_irq
    b       v_fiq
v_und:  ENTRY 1, 4
v_svc:  ENTRY 2, 0
v_pabt: ENTRY 3, 4
v_dabt: ENTRY 4, 8
v_irq:  ENTRY 6, 4
v_fiq:  ENTRY 7, 4
trap_common:
    sub     sp, sp, #8
    stmia   sp, {sp, lr}^
    nop
    mov     r0, sp
    bic     sp, sp, #7                  // AAPCS alignment; r0 keeps the exact frame
    bl      trap_entry
    mov     r4, r0                      // r4 is reloaded from the frame below
    bic     sp, r0, #7
    bl      trap_exit                   // now off the old stack: release the lock
    mov     sp, r4
    clrex
    ldmia   sp, {sp, lr}^
    nop
    add     sp, sp, #8
    ldmia   sp!, {r0-r12, lr}
    rfeia   sp!

.section .bss.boot_stack, "aw", %nobits
.balign 4096
.skip 32768
.global __boot_stack_top
__boot_stack_top:
