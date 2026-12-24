/* Nebula Mobile AArch64 entry + EL1 vectors. SPDX-License-Identifier: Apache-2.0
 * Trap frame (288 bytes): x0..x30 @ i*8, sp_el0 @248, elr_el1 @256, spsr_el1 @264. */
.section .text.boot, "ax"
.global _start
_start:
    /* Linux arm64 Image header: bootloaders and QEMU pass the DTB in x0 for this format. */
    b       primary_entry
    .long   0
    .quad   __text_offset               // from the 2 MiB-aligned RAM base
    .quad   __image_size                // includes BSS so the DTB is not placed over it
    .quad   0x2                         // little-endian, 4 KiB pages
    .quad   0
    .quad   0
    .quad   0
    .ascii  "ARM\x64"
    .long   0
primary_entry:
    msr     daifset, #0xf
    mov     x19, x0                     // DTB pointer from the loader
    adr     x9, _start                  // Not position independent: park if the loader
    ldr     x10, =_start                // put us anywhere but the link address.
    cmp     x9, x10
    b.ne    park
    bl      el_setup
    msr     tpidr_el1, xzr              // logical CPU 0
    adrp    x9, __bss_start
    add     x9, x9, :lo12:__bss_start
    adrp    x10, __bss_end
    add     x10, x10, :lo12:__bss_end
3:  cmp     x9, x10
    b.hs    4f
    str     xzr, [x9], #8
    b       3b
4:  // Drop any stale cache lines over BSS (page tables live there) before caches go on.
    dsb     sy
    mrs     x11, ctr_el0
    ubfx    x11, x11, #16, #4
    mov     x12, #4
    lsl     x12, x12, x11
    adrp    x9, __bss_start
    add     x9, x9, :lo12:__bss_start
6:  dc      ivac, x9
    add     x9, x9, x12
    cmp     x9, x10
    b.lo    6b
    dsb     sy
    adrp    x9, __boot_stack_top
    add     x9, x9, :lo12:__boot_stack_top
    mov     sp, x9
    adrp    x9, nebula_vectors
    add     x9, x9, :lo12:nebula_vectors
    msr     vbar_el1, x9
    isb
    mov     x0, x19
    bl      kmain
park:
    msr     daifset, #0xf
5:  wfe
    b       5b
.ltorg

/* Leave the core in EL1h with the MMU off and nothing inherited from firmware, at
 * whichever of EL2 or EL1 it arrived. Uses no stack; clobbers x9. */
el_setup:
    mrs     x9, CurrentEL
    lsr     x9, x9, #2
    cmp     x9, #1
    b.eq    el1_init
    cmp     x9, #2
    b.ne    park
    // Drop EL2 -> EL1 (AArch64), leaving the generic timer reachable.
    mov     x9, #(1 << 31)
    msr     hcr_el2, x9
    mov     x9, #0x33ff
    msr     cptr_el2, x9
    msr     hstr_el2, xzr
    mrs     x9, cnthctl_el2
    orr     x9, x9, #3
    msr     cnthctl_el2, x9
    msr     cntvoff_el2, xzr
    mrs     x9, midr_el1                // EL1 reads of MIDR/MPIDR come from these, which
    msr     vpidr_el2, x9               // are unknown after reset.
    mrs     x9, mpidr_el1
    msr     vmpidr_el2, x9
    mrs     x9, id_aa64pfr0_el1
    ubfx    x9, x9, #24, #4             // GIC system registers present?
    cbz     x9, 7f
    mrs     x9, S3_4_C12_C9_5           // ICC_SRE_EL2: SRE | Enable (lets EL1 use it)
    orr     x9, x9, #1
    orr     x9, x9, #8
    msr     S3_4_C12_C9_5, x9
    isb
    msr     S3_4_C12_C11_0, xzr         // ICH_HCR_EL2
7:
    ldr     x9, =0x30d00800             // SCTLR_EL1 RES1, MMU and caches off
    msr     sctlr_el1, x9
    mov     x9, #0x3c5                  // EL1h, DAIF masked
    msr     spsr_el2, x9
    msr     elr_el2, x30                // "return" into EL1
    ldr     x9, =0x30d00800
    msr     sctlr_el1, x9
    adr     x9, el1_init
    msr     elr_el2, x9
    eret
el1_init:
    ldr     x9, =0x30d00800             // SCTLR_EL1 RES1, MMU and caches off
    msr     sctlr_el1, x9
    msr     cpacr_el1, xzr              // FP/SIMD traps: the kernel is soft-float
    msr     cntkctl_el1, xzr            // no EL0 counter/timer access
    msr     tpidr_el0, xzr
    msr     cntv_ctl_el0, xzr           // firmware may have left a timer running
    isb
    ret
.ltorg

/* PSCI CPU_ON target. x0 = logical CPU number. The primary cleaned SECONDARY_BOOT to
 * memory, so it can be read with the MMU off; no stack is touched until the MMU is on. */
.global secondary_entry
secondary_entry:
    msr     daifset, #0xf
    mov     x19, x0
    bl      el_setup
    msr     tpidr_el1, x19
    adrp    x9, SECONDARY_BOOT
    add     x9, x9, :lo12:SECONDARY_BOOT
    ldp     x10, x11, [x9]              // MAIR, TCR
    ldp     x12, x13, [x9, #16]         // TTBR0, SCTLR bits
    msr     mair_el1, x10
    msr     tcr_el1, x11
    msr     ttbr0_el1, x12
    dsb     ish
    isb
    tlbi    vmalle1
    ic      iallu
    dsb     ish
    isb
    mrs     x9, sctlr_el1
    orr     x9, x9, x13
    msr     sctlr_el1, x9
    isb
    adrp    x9, __secondary_stacks
    add     x9, x9, :lo12:__secondary_stacks
    add     x9, x9, x19, lsl #14        // 16 KiB each; top of stack n-1 for CPU n
    mov     sp, x9
    adrp    x9, nebula_vectors
    add     x9, x9, :lo12:nebula_vectors
    msr     vbar_el1, x9
    isb
    mov     x0, x19
    bl      ksecondary
    b       park

.macro VENTRY n
    .balign 128
    sub     sp, sp, #288
    stp     x0, x1, [sp, #0]
    mov     x0, #\n
    b       trap_common
.endm

.section .text.vectors, "ax"
.balign 2048
.global nebula_vectors
nebula_vectors:
    VENTRY 0
    VENTRY 1
    VENTRY 2
    VENTRY 3
    VENTRY 4
    VENTRY 5
    VENTRY 6
    VENTRY 7
    VENTRY 8
    VENTRY 9
    VENTRY 10
    VENTRY 11
    VENTRY 12
    VENTRY 13
    VENTRY 14
    VENTRY 15

.balign 128
trap_common:
    stp     x2, x3, [sp, #16]
    stp     x4, x5, [sp, #32]
    stp     x6, x7, [sp, #48]
    stp     x8, x9, [sp, #64]
    stp     x10, x11, [sp, #80]
    stp     x12, x13, [sp, #96]
    stp     x14, x15, [sp, #112]
    stp     x16, x17, [sp, #128]
    stp     x18, x19, [sp, #144]
    stp     x20, x21, [sp, #160]
    stp     x22, x23, [sp, #176]
    stp     x24, x25, [sp, #192]
    stp     x26, x27, [sp, #208]
    stp     x28, x29, [sp, #224]
    str     x30, [sp, #240]
    mrs     x21, sp_el0
    str     x21, [sp, #248]
    mrs     x21, elr_el1
    mrs     x22, spsr_el1
    stp     x21, x22, [sp, #256]
    mov     x1, x0                      // slot number
    mov     x0, sp                      // frame pointer
    bl      trap_entry                  // returns frame pointer to resume
    mov     sp, x0
    bl      trap_exit                   // now off the old stack: release the lock
    ldp     x21, x22, [sp, #256]
    msr     elr_el1, x21
    msr     spsr_el1, x22
    ldr     x21, [sp, #248]
    msr     sp_el0, x21
    ldp     x0, x1, [sp, #0]
    ldp     x2, x3, [sp, #16]
    ldp     x4, x5, [sp, #32]
    ldp     x6, x7, [sp, #48]
    ldp     x8, x9, [sp, #64]
    ldp     x10, x11, [sp, #80]
    ldp     x12, x13, [sp, #96]
    ldp     x14, x15, [sp, #112]
    ldp     x16, x17, [sp, #128]
    ldp     x18, x19, [sp, #144]
    ldp     x20, x21, [sp, #160]
    ldp     x22, x23, [sp, #176]
    ldp     x24, x25, [sp, #192]
    ldp     x26, x27, [sp, #208]
    ldp     x28, x29, [sp, #224]
    ldr     x30, [sp, #240]
    add     sp, sp, #288
    eret

.section .bss.boot_stack, "aw", %nobits
.balign 4096
.skip 32768
.global __boot_stack_top
__boot_stack_top:
__secondary_stacks:
.skip 3 * 16384
