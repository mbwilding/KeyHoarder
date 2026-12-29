MEMORY
{
  BOOT2 : ORIGIN = @BASE@, LENGTH = 256
  FLASH : ORIGIN = @START@, LENGTH = @LENGTH@
  RAM : ORIGIN = 0x20000000, LENGTH = 264K
}
SECTIONS {
  .boot2 : { KEEP(*(.boot2)) } > BOOT2
} INSERT BEFORE .vector_table;
ASSERT(SIZEOF(.boot2) == 256, "Missing RP2040 boot stage")
