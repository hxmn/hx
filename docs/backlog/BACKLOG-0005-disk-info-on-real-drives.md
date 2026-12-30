# BACKLOG-0005: Run `hx disk-info` on real drives and on a Mac

Found in PLAN-0007, section 7. It was developed in a Linux VM, whose drives are
virtual. SMART is covered by reports of real drives, macOS only by made-up
output of `diskutil`. Four SATA HDDs joined by LVM were read correctly on Linux,
without a test. A USB stick without SMART went through `--allow-full-test` there.

- An HDD, a SATA SSD, an NVMe SSD and a USB drive, with
  `--allow-lite-test`: does the self-test start, show progress and end?
- An array of a MegaRAID controller, with SATA and with SAS drives: are all
  drives found and read, and does `--allow-lite-test` start their self-tests?
  Only the emulated controller of QEMU was tried; its drives have no SMART.
- macOS: a volume of the internal SSD and an external drive, with and without
  `smartmontools`, and `--no-sudo`.
