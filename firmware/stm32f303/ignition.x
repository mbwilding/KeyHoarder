MEMORY
{
  /* The vendor loader owns 0x08000000..0x08002000 and is never written. */
  /* 0x0801C000..0x08020000 holds the settings slots, see src/store.rs. */
  FLASH : ORIGIN = 0x08002000, LENGTH = 0x1A000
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
