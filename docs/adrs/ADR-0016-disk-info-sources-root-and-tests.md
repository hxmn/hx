# ADR-0016: Where `hx disk-info` gets its facts, what runs as root, what it tests

- Status: Accepted
- Date: 2026-12-30
- Choices: [CHOICE-0003](../choices/done/CHOICE-0003-disk-info-tests.md),
  [CHOICE-0004](../choices/done/CHOICE-0004-disk-info-without-a-password.md),
  [CHOICE-0005](../choices/done/CHOICE-0005-disk-info-volumes-without-a-copy.md),
  [CHOICE-0006](../choices/done/CHOICE-0006-disk-info-raid-controllers.md),
  [CHOICE-0007](../choices/done/CHOICE-0007-disk-info-time-limits.md)

## Context

PLAN-0007 asks for all that can be known about a disk, on Linux and macOS,
with and without root, and for optional tests. The disk usually holds the
running system.

## Decision

### Sources

- Linux: `/sys`, the database of udev and `/proc/self/mountinfo`. They need
  no root and no program, and unlike the output of `lsblk` they do not depend
  on its version.
- macOS: `diskutil` and `system_profiler`, which print property lists and
  JSON.
- Health: `smartctl` with `--json`. It knows the quirks of thousands of
  drives. Without it hx says how to install it and shows the rest. On macOS
  `diskutil` then gives a part of the values.
- A virtual drive has no health of its own, so `smartctl` is not run on it.
- Nor is it run on an SD card, which has no SMART. hx points to
  `--allow-full-test` instead, and asks for no password without a test.
- A USB stick rarely has it, but `smartctl` is asked, because an SSD in an
  adapter can look the same. When all of a stick could be read, the verdict
  stays unknown: that says nothing about its wear.
- Neither has an array of a RAID controller. For the driver `megaraid_sas`, hx
  asks each drive that `smartctl --scan` finds behind the controller. These
  physical drives are drives of the report, but not layers: which array they
  belong to is not known.

### Without a device

hx lists the drives and asks, also when there is only one: a drive is a rare
thing to look at, and the list is an answer of its own. Devices made of files
or memory (`loop`, `zram`), arrays and volumes are not listed, nor are empty
card readers. The virtual drives of a virtual machine are, because it has no
others. Outside a terminal hx exits with 2 and names the drives.

### Root

- hx does not run as root. What needs root is a separate function,
  `inspect()`. It runs in one helper, `sudo hx __disk-info-root <request>`,
  or in hx itself with `--no-sudo` and when hx is root already.
- One helper rather than `sudo` before each tool: a self-test can take a day,
  and `sudo` forgets the password after some minutes.
- The helper looks for tools in a fixed list of directories, not in `PATH`.
- `sudo` is not used when nothing needs it.
- Outside a terminal `sudo` cannot ask for a password. hx then goes on without
  root and a note says that the report is not complete (CHOICE-0004). Other
  commands exit with 2 there, but this one changes nothing, and a part of
  the facts is better than none.

### Tests

- Tests only read, so they are safe on a mounted disk. No flag makes hx
  write to a device.
- A self-test runs inside the drive, on every drive below the device. The
  read tests go through the device as given, with all its layers.
- The read tests avoid the page cache: `O_DIRECT` on Linux, `/dev/rdisk*` on
  macOS.
- `--allow-full-test` lets the drive read its own surface. hx reads all of it
  only when a drive cannot, because doing both takes twice as long.

### Time limits

A broken device may answer late or never, so nothing waits for it forever
(CHOICE-0007).

- One read: 3 minutes. Linux itself gives up on a SCSI command after 30 seconds
  and tries five more times, so a drive that reports a bad sector is still heard.
  Then the tests end, the drive is failing, and what was read is kept.
- Reads that fail: 10 minutes in all while every byte is read, 2 minutes in the
  speed test. Otherwise a region of bad sectors could take days.
- A program such as `smartctl` or `diskutil`: 2 minutes.
- A self-test: three times what the drive says, at least 15 minutes and at most
  72 hours. It goes on in the drive.
- The whole read has no limit, because a large HDD takes a day. hx shows the bytes,
  the speed and the time left twice a second, and after 5 seconds without an
  answer how long it has been waiting.

Nobody can interrupt a read that hangs in the system. So a thread of its own
reads, and hx leaves it behind. The root helper cannot end before that read
does; hx waits 5 seconds for it. With `--no-sudo`, or as root, hx shows its report
but may itself end only when the device is unplugged.

### Verdict

Failing, attention, good or unknown, from fixed rules in `verdict.rs`. The
drive's own verdict is not enough: many drives with unreadable sectors still
call themselves healthy. Each finding is shown, so nobody has to trust one
word.

- A volume that needs several drives is lost with the first of them. hx works
  that out from `/sys`, so it says so without root, and also when one of its
  drives is selected. It always needs attention, also while all of these drives
  are sound: people who joined drives on purpose should still know what they
  risk (CHOICE-0005).
- Where hx cannot tell whether there is a copy, it says nothing.
- A drive needs attention from 5 °C below its limit.
- An array of a RAID controller is judged by all drives behind the controller. A
  finding that is good to know says what stays hidden (CHOICE-0006).
- The age of a drive is shown and not judged. At Backblaze, failures of HDDs
  rise only after about [ten years][backblaze], so a limit would be a guess.

[backblaze]: https://www.backblaze.com/blog/are-hard-drives-getting-better-lets-revisit-the-bathtub-curve/

### JSON report

`--json` prints the same facts as one object. Its types are separate from the
messages of the root helper, so those can change without breaking scripts. It
needs no other flag, because nothing is changed, but it needs a device: a
question has no place in a report. Notes are part of it.

### Exit code

0 when the device could be read, whatever its health: a report about a bad
disk is a success. 1 when an allowed test failed or none could run.

### Colours

`anstyle`, which clap already uses, writes the colours. They are off with
`--no-color`, with `NO_COLOR`, on a `dumb` terminal and outside a terminal.

## Consequences

- The best report needs `smartmontools` and root.
- Ctrl-C ends hx and its read tests. A self-test goes on inside the drive;
  `smartctl -X` stops it.
- Whoever can replace the hx binary can wait for the next `sudo`, as in
  ADR-0009.

## Alternatives considered

- Reading SMART with ioctls: no `smartctl` needed, but it takes `unsafe`
  code, which ADR-0015 forbids, and a database of drives.
- `udisks2` over D-Bus: SMART without root, but Linux desktops only.
- `storcli` for RAID controllers: knows the arrays and their drives, but it is
  not free software and has another name for some makers.
- `lsblk --json`: simpler, but columns come and go with its version, and
  macOS has none.
- Running all of hx as root: far more code with rights it does not need.
