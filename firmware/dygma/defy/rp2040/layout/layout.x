ENTRY(inspect_layout)
PHDRS {
    code PT_LOAD FLAGS(5);
    ram PT_LOAD FLAGS(6);
    stack PT_LOAD FLAGS(6);
}
MEMORY {
    FLASH (rx) : ORIGIN = 0x10006200, LENGTH = 0x1003aee4 - 0x10006200
    RAM (rw) : ORIGIN = 0x200000c0, LENGTH = 0x2003c000 - 0x200000c0
    STACK (rw) : ORIGIN = 0x2003c000, LENGTH = 16K
}
SECTIONS {
    .text : { KEEP(*(.text.exception .text.panic_stop)) *(.text .text.*) KEEP(*(.rodata.release)) *(.rodata .rodata.*) . = ALIGN(4); } > FLASH :code
    .data : { *(.data .data.*) } > RAM :ram
    .bss (NOLOAD) : { __bss_start = .; *(.bss .bss.*) . = ALIGN(8); __bss_end = .; } > RAM :ram
    .stack (NOLOAD) : { . += LENGTH(STACK); __stack_top = .; } > STACK :stack
    .inspection 0 (INFO) : { KEEP(*(.inspection)) }
    .stack_sizes 0 (INFO) : { KEEP(*(.stack_sizes)) }
    /DISCARD/ : { *(.ARM.exidx* .ARM.extab*) }
}
ASSERT(SIZEOF(.data) == 0, "Initialised RAM requires an explicit copy plan")
