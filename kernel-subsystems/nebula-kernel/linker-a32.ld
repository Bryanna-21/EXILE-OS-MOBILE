/* Nebula Mobile: ARMv7-A, QEMU virt. RAM 0x4000_0000, raw zImage loaded at +64K. */
ENTRY(_start)
SECTIONS
{
    . = DEFINED(LOAD_ADDR) ? LOAD_ADDR : 0x40010000;
    __kernel_start = .;
    .text : ALIGN(4096) {
        __text_start = .;
        KEEP(*(.text.boot))
        KEEP(*(.text.vectors))
        *(.text .text.*)
        . = ALIGN(4096);
        __text_end = .;
    }
    .user.text : ALIGN(4096) {
        __user_start = .;
        KEEP(*(.user.text))
        . = ALIGN(4096);
        __user_end = .;
    }
    .rodata : ALIGN(4096) {
        __rodata_start = .;
        *(.rodata .rodata.*)
        . = ALIGN(4096);
        __rodata_end = .;
    }
    .ARM.exidx : { *(.ARM.exidx*) }
    .data : ALIGN(4096) { *(.data .data.*) . = ALIGN(4096); }
    __file_size = . - __kernel_start;
    .bss (NOLOAD) : ALIGN(16384) {
        __bss_start = .;
        *(.bss .bss.* COMMON)
        . = ALIGN(4096);
        __bss_end = .;
    }
    __kernel_end = .;
    __image_size = __kernel_end - __kernel_start;
    ASSERT((__kernel_end - 1) / 0x100000 == __kernel_start / 0x100000, "image must not cross a mapping block")
    /DISCARD/ : { *(.eh_frame*) *(.comment) *(.note*) }
}
