MEMORY
{
  /* Keep 0x6E000 onwards reserved until the installed bootloader is verified. */
  FLASH : ORIGIN = 0x0002E000, LENGTH = 0x40000
  RAM   : ORIGIN = 0x20009400, LENGTH = 0x16C00
}

/* Keep eight byte aligned .rodata and .data loads contiguous. */
SECTIONS
{
  .text_align : { FILL(0x00); . = ALIGN(8); } > FLASH
}
INSERT AFTER .text;

SECTIONS
{
  .flash_align : { . = ALIGN(8); } > FLASH
}
INSERT AFTER .rodata;
