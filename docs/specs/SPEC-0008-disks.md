# Disks

What `hx disk-info` relies on. Checked with Linux 7.0, smartctl 7.5 and
`cryptsetup`, `lvs` of Ubuntu 26.04, and with the MegaRAID controller that QEMU
10.2 emulates. The part about macOS is from
documentation and has not been checked on a Mac yet (BACKLOG-0005).

## Linux

- `/sys/dev/block/<major>:<minor>` links to the directory of a device. A
  partition has a file `partition` and lies in the directory of its drive.
  `slaves` names the devices directly below a mapped device or an array.
- `st_rdev` has another type on macOS than on Linux.
- `hidden` is 1 for the paths of an NVMe drive with several of them; they have
  no entry in `/dev`. A card reader without a card has the size 0.
- `size` and the sectors in `stat` count 512 bytes, whatever the drive uses.
- `slaves` of a linear or striped logical volume are its physical volumes. A
  mirrored, RAID or cached one lies on hidden volumes with names that end with
  `_rimage_<n>`, `_rmeta_<n>`, `_mimage_<n>`, `_cdata`, `_cmeta` or `_cvol`, and
  `pvmove<n>` copies from one physical volume to another. A volume of the LVM
  type `raid0` has `_rimage_<n>` too, so without root it looks like a RAID.
- `md/level` is `linear`, `raid0`, `raid1`, `raid4`, `raid5`, `raid6` or
  `raid10`.
- `dm/uuid` starts with `LVM-`, `CRYPT-<type>-` or `part<number>-`.
- `queue/rotational` is 1 for many virtual drives, USB adapters and USB sticks.
- `removable` is 1 for a USB stick and for a card reader, and 0 for a USB
  adapter with a drive. Some large sticks say 0 too.
- `device/vendor` is `ATA` for every SATA drive and a number for virtio.
- udev keeps what it knows in `/run/udev/data/b<major>:<minor>`, in lines
  `E:<key>=<value>`. Everybody may read it.
- btrfs mounts have a device number of their own in `mountinfo`, so they are
  found by the source.
- A read with `O_DIRECT` needs a buffer, an offset and a length that are
  multiples of the logical sector size. Some file systems refuse the flag with
  `EINVAL`; block devices do not.
- `device/type` of an `mmcblk<n>` is `SD` or `SDcombo` for an SD card and `MMC`
  for soldered eMMC.
- `device/timeout` is how long a SCSI command may take, by default 30 seconds. The
  driver `sd` tries five more times.
- A process does not end while one of its threads waits for a disk, not even
  after `SIGKILL`.
- `lvs` and `cryptsetup status` need root.
- A SCSI device lies in a directory `<host>:<channel>:<target>:<lun>`.
  `class/scsi_host/host<n>/proc_name` names the driver. `megaraid_sas` shows its
  arrays on the channels from 2 on, and drives that it passes through below
  (`MEGASAS_IS_LOGICAL` in its source). `queue/rotational` of an array says
  nothing about its drives.

## smartctl

- The exit code is a set of bits. Bits 0 and 1 mean that there is no report,
  bit 2 that a command failed; the others describe the drive.
- `--json=co` adds the plain output, which has the only reason for some
  refusals.
- `nvme_smart_health_information_log`: a data unit is 512,000 bytes.
  `critical_warning` is a set of bits.
- ATA attributes 5, 187, 197 and 198 count bad sectors and lost data in `raw`.
  They are 0 on a sound drive. 197 and 198 do not go down on every drive when a
  sector is replaced or can be read again, says `man smartd.conf`: a WD Gold had
  9769 in 198, 32 in 197 and 0 in 5. Only attributes 241 and 242 named `Total_LBAs_*`
  count sectors; other names mean other units.
- `temperature.op_limit_max` is the highest temperature the maker recommends,
  `temperature.lifetime_max` the highest the drive has had. A WD Gold of 4 TB
  has the limit 60 °C.
- `temperature.current` is 0 for a SCSI device without a sensor, such as an
  array of a RAID controller.
- `lifetime_hours` in the ATA self-test log has 16 bits and starts again at 0
  after 65,535 hours.
- `passed` is missing for a self-test that was stopped. An entry with the
  status `0xf_` is still running, although `passed` is true.
- A running self-test: ATA `ata_smart_data.self_test.status` is `0xf_`, NVMe
  `nvme_self_test_log.current_self_test_operation` is not 0, SCSI the result of
  `scsi_self_test_<n>` is 15.
- `--scan` lists all drives behind controllers of the driver `megaraid_sas`, as
  the device `/dev/bus/<host>` with the type `megaraid,<n>`, but not which array
  they belong to. Without root it leaves them out and does not say so. It
  creates `/dev/megaraid_sas_ioctl_node`.
- An array of such a controller is refused with "please try adding
  '-d megaraid,N'" only if it calls itself `MegaRAID`, `PERC` or `LSI`. Others,
  such as `AVAGO AsustekPIKE3108`, give a report without any health.
- For a SATA drive behind such a controller, `passed` comes from the attributes,
  because the controller does not hand on the answer of the drive.
- It cannot ask SD cards and eMMC. For `/dev/mmcblk<n>` it says "Unable to detect
  device type", on macOS "Operation not supported by device".
- Unknown USB adapters are refused with "Unknown USB bridge"; most of them work
  with `-d sat`. A USB stick then fails with "A mandatory SMART command failed:
  exiting. To continue, add one or more '-T permissive' options", which does not
  help there.

## macOS

- An APFS container with several `APFSPhysicalStores` is a Fusion drive, which
  keeps each block once.
- `/dev/rdisk<n>` is `/dev/disk<n>` without a cache.
- `diskutil list -plist`: an APFS container is a disk of its own, with its
  partitions in `APFSPhysicalStores`. The running system is a snapshot in
  `MountedSnapshots` of a volume.
- `diskutil info -plist`: `SMARTStatus` is `Verified`, `Failing` or
  `Not Supported`. `SMARTDeviceSpecificKeysMayVaryNotGuaranteed` has the values
  of the `NVMe` health log. `<name>_0` is the lower half of a 128-bit number,
  `TEMPERATURE` is in Kelvin. `WritableMedia` is false for a locked SD card.
  `WritableVolume` is false for everything that is not mounted, also for a
  whole drive.
- An SD card in the slot of a Mac has the `BusProtocol` `Secure Digital`, no
  `SolidState`, and as `MediaName` the name of the reader, such as
  `Built In SDXC Reader`.
