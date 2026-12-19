ENTRY(start)
SECTIONS
{
  .vectors 0 : { LONG(0x200c0000) LONG(start) }
  .text 0x80000 : { *(.text .text.*) *(.rodata .rodata.*) }
  .data 0x20040000 : { *(.data .data.*) }
  .bss : { *(.bss .bss.*) }
  /DISCARD/ : { *(.ARM.exidx*) }
}
