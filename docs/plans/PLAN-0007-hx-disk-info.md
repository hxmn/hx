# PLAN-0007 `hx disk-info`: plan

| | |
|---|---|
| Status | Implemented in the commits that follow this plan |
| Date | 2026-12-30 |
| Delivers | `hx disk-info`, in the next release |
| Decisions | [ADR-0016](../adrs/ADR-0016-disk-info-sources-root-and-tests.md); [CHOICE-0003](../choices/done/CHOICE-0003-disk-info-tests.md), [CHOICE-0004](../choices/done/CHOICE-0004-disk-info-without-a-password.md) |

## 1. Goal

**PLAN-0007.** `hx disk-info <DEVICE>` shows everything that can be found out
about a disk: what lies below and above the device, how full it is, which
drive it ends on, and whether that drive is healthy.

| # | Requirement | Where |
|---|-------------|-------|
| 1 | The path of any block device: a drive, a partition, or a mapped volume such as `/dev/mapper/my--vg-root`. | 2 |
| 2 | Becomes root with `sudo` by itself; `--no-sudo` shows what the user may see. | 3 |
| 3 | `--allow-lite-test` and `--allow-full-test`. Without them nothing is tested. | 4 |
| 4 | HDD and SSD, Linux and macOS. | 2 |
| 5 | A clear picture in the terminal; `--no-color` for a monochrome one. | 5 |
| 6 | `hx di` is short for it. Without a device it lists the drives of the computer and asks for one. | 6 |

## 2. What is read

1. The layers: every device below the given one, down to the drives, and
   every device on top of it. Linux: `/sys`. macOS: `diskutil`.
2. For each layer its size, file system, mount points and free space.
3. For each drive its model, kind, connection, sector sizes, and what it has
   read and written since the system started.
4. With root: SMART (`smartctl`), the volume group (`lvs`) and the cipher
   (`cryptsetup status`).

## 3. Root

hx itself stays an ordinary process. If something needs root, it starts one
helper, `sudo hx __disk-info-root <request>`, which runs the tools and the
tests and answers in JSON lines. Nothing needs root, no `sudo`.

## 4. Tests

Both only read. The levels are defined in CHOICE-0003.

| | lite, about 3 minutes | full, hours |
|---|---|---|
| Read speed at 60 places and the latency of small reads | yes | yes |
| Self-test of the drive | short | extended |
| Every byte read by hx | no | if a drive has no self-test |

## 5. Output

A headline with the verdict and the reasons for it, then sections: layers as
a tree, space and wear as meters, one block per drive, tests with a chart of
the read speed across the disk. The 16 colours of the terminal, so that its
theme applies. A colour never stands alone: a sign and a word say the same.

## 6. Layout

```
crates/hx-disk-info/src/
  model.rs      Layer, Drive, Filesystem, Mount
  graph.rs      which layers belong to the selected one
  linux/        /sys, udev's database, mountinfo
  macos/        diskutil and system_profiler
  smart/        what smartctl says
  volume.rs     lvs and cryptsetup
  testing/      read speed, self-tests, surface
  inspect.rs    the part that may need root: Request, Inspection
  verdict.rs    findings and the verdict
crates/hx/src/commands/disk_info/
  mod.rs        run()
  choose.rs     the list of drives to choose from
  root.rs       sudo, the hidden subcommand
  render/       sections, meters, chart
crates/hx/src/ui/paint.rs   colours
```

## 7. Steps

- [x] Facts checked: `smartctl` 7.5 and its source, `/sys`, udev, `sudo`.
- [x] Domain crate with unit tests on a made-up `/sys` and on real reports.
- [x] Command, help, agent reference, end-to-end tests.
- [x] Runs in a Linux VM with a real LVM volume, with and without root.
- [ ] A run on a Mac and on a computer with a real HDD and SSD
      ([BACKLOG-0005](../backlog/BACKLOG-0005-disk-info-on-real-drives.md)).

## 8. Out of scope

- Tests that write, and repairing anything.
- Drives behind a RAID controller, which need `smartctl -d`.
- A JSON report, a config section.
