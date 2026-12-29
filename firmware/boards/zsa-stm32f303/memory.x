MEMORY
{
  FLASH : ORIGIN = @APPLICATION@, LENGTH = @LENGTH@
  RAM   : ORIGIN = 0x20000000, LENGTH = 0x8000
  CCM   : ORIGIN = 0x10000000, LENGTH = 0x2000
}

/* The core coupled memory holds the settings, written at start, so it is not loaded. */
SECTIONS
{
  .stack_sizes 0 (INFO) : { KEEP(*(.stack_sizes)) }
  .ccm (NOLOAD) : ALIGN(4)
  {
    *(.ccm .ccm.*);
  } > CCM
} INSERT AFTER .got;
