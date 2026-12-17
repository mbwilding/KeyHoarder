MEMORY
{
  /* Keep 0x6E000 onwards reserved until the installed bootloader is verified. */
  FLASH : ORIGIN = 0x0002E000, LENGTH = 0x40000
  RAM   : ORIGIN = 0x20009400, LENGTH = 0x16C00
}
