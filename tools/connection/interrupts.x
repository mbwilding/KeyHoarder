ENTRY(start)
SECTIONS
{
  .vectors 0 : { LONG(0x20020000) LONG(start) }
  .text 0x1000 : { *(.text .text.*) *(.rodata .rodata.*) }
  .data 0x20002000 : { *(.data .data.*) }
  .bss : { *(.bss .bss.*) }
  /DISCARD/ : { *(.ARM.exidx*) }
}
