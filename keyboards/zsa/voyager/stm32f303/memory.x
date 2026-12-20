MEMORY
{
  /* The vendor loader owns 0x08000000..0x08002000 and is never written. */
  /* 0x0801A000..0x08020000 is kept for settings. See docs/voyager.md. */
  FLASH : ORIGIN = 0x08002000, LENGTH = 0x18000
  RAM   : ORIGIN = 0x20000000, LENGTH = 0x8000
  CCM   : ORIGIN = 0x10000000, LENGTH = 0x2000
}

/* Statics fill most of RAM, so start-up moves the stack to the core coupled memory. The
   vector table keeps a stack pointer in RAM, as the vendor's images have. */
_ccm_stack_start = ORIGIN(CCM) + LENGTH(CCM);
