## hx disk-info

Shows everything that is known about a block device: the devices below and
on top of it, free space, the drive it ends on, and the health of that drive.
It never writes to a device, so it has no `--dry-run` and no `--yes`.

### Synopsis

```
hx disk-info [DEVICE] [--no-sudo] [--allow-lite-test] [--allow-full-test] [--no-color]
```

`hx di` is the same command.

### Arguments and flags

| Flag | Effect |
|------|--------|
| `DEVICE` | A drive, partition or volume: `/dev/nvme0n1`, `/dev/sda2`, `/dev/mapper/my--vg-root`, on macOS `/dev/disk3s1`. Mount points and files are refused with exit code 1. Without it hx asks which drive to show; outside a terminal it exits with code 2 and names the drives on stderr. |
| `--no-sudo` | Do not become root. On Linux the health of the drive, the volume group and the cipher are then missing. |
| `--allow-lite-test` | Also measure the read speed and run the short self-test of each drive. About 3 minutes. |
| `--allow-full-test` | Also measure the read speed and run the extended self-test of each drive. Reads every byte of `DEVICE` if a drive has no self-test. Hours, up to a day for a large HDD. Wins over `--allow-lite-test`. |
| `--no-color` | No colors. They are also off with `NO_COLOR` and when stdout is not a terminal. |

### Root

hx asks for `sudo` only when something needs it. Outside a terminal it cannot
ask for a password: if `sudo` needs one, hx exits with code 2 and shows
nothing. Then pass `--no-sudo`, and tell the user which facts are missing.
Do not run hx itself with `sudo`.

### Tests

Tests only read and are safe on a mounted disk, but slow it down. Start one
only if the user asks for it. The full test usually outlives the time limit
of a tool call. When hx is stopped, a self-test goes on inside the drive;
`sudo smartctl -X <DEVICE>` stops it. Read speeds of parts of an SSD that were
never written are higher than what the flash memory can do.

### Output

Text for people, in sections: the verdict with its reasons, `Layers`,
`Space`, `Device`, and for each drive `Drive` and `Health of`, then `Tests`.
There is no JSON report. Notes about what is missing go to stderr.

| Verdict | Meaning |
|---------|---------|
| `FAILING` | Data is in danger: the drive expects to fail, a self-test failed, an attribute reached its limit, or something could not be read during a test. Advise a backup before anything else. |
| `NEEDS ATTENTION` | Bad sectors, data errors, 90% of the endurance used, too hot, a degraded array, errors on record in the file system, or a file system that is 95% full. |
| `HEALTHY` | Every drive calls itself healthy and nothing else is wrong. |
| `HEALTH UNKNOWN` | A drive says nothing: it is virtual, `smartctl` is missing, or hx was not root. This is not a good sign or a bad one. |

The health comes from `smartctl` (package `smartmontools`). On macOS a part
of it is known without. Drives behind a hardware RAID controller are not
looked into.

### Exit codes

0 when the device could be read, also for a failing drive: read the verdict.
1 when `DEVICE` is no disk, hx could not become root, an allowed test found
an error, or no allowed test had a result.
