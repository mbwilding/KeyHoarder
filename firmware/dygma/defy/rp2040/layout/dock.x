ENTRY(start)
MEMORY {
    FLASH : ORIGIN = 0, LENGTH = 256K
    RAM : ORIGIN = 0x20000000, LENGTH = 16K
}
SECTIONS {
    .vectors : { LONG(0x20004000) LONG(start) } > FLASH
    .text : { *(.text .text.*) *(.rodata .rodata.*) } > FLASH
    .data : { *(.data .data.*) } > RAM
    .bss : { *(.bss .bss.*) } > RAM
    /DISCARD/ : { *(.ARM.exidx*) }
}
