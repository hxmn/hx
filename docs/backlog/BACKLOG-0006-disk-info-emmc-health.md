# BACKLOG-0006: Show the health of eMMC in `hx disk-info`

Found while SD cards were added. `smartctl` cannot ask eMMC, so hx prints its
refusal as a note and the verdict is `HEALTH UNKNOWN`. Linux is said to have the
wear in `device/life_time` and the spare blocks in `device/pre_eol_info` of an
`mmcblk<n>`. Check that on a real device, then show both without `smartctl`.
