## hx disk-info

Shows everything that is known about a block device: the devices below and
on top of it, free space, the drive it ends on, and the health of that drive.
It never writes to a device, so it has no `--dry-run` and no `--yes`.

### Synopsis

```
hx disk-info [DEVICE] [--no-sudo] [--allow-lite-test] [--allow-full-test] [--no-color] [--json]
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
| `--json` | Print one JSON report on stdout instead of the text. Requires `DEVICE`, and no other flag. |

### Root

hx asks for `sudo` only when something needs it. Outside a terminal it cannot
ask for a password: if `sudo` needs one, hx goes on without root, as with
`--no-sudo`, and a note says that the report is not complete. The exit code
does not tell: look for that note, on stderr or in `notes`, and tell the user
which facts are missing. An allowed test can then usually not run, which is exit
code 1.
Do not run hx itself with `sudo`.

### Tests

Tests only read and are safe on a mounted disk, but slow it down. Start one
only if the user asks for it. The full test usually outlives the time limit
of a tool call. When hx is stopped, a self-test goes on inside the drive;
`sudo smartctl -X <DEVICE>` stops it. A read without an answer for 3 minutes ends
the tests, and so do 10 minutes of failing reads. Read speeds of parts of an SSD that were
never written are higher than what the flash memory can do.

### Output

Text for people, in sections: the verdict with its reasons, `Layers`,
`Drives` when there are several, `Space`, `Device`, and for each drive `Drive` and `Health of`, then `Tests`.
Notes about what is missing go to stderr. Programs should use `--json`.

| Verdict | Meaning |
|---------|---------|
| `FAILING` | Data is in danger: the drive expects to fail, a self-test failed, an attribute reached its limit, or something could not be read during a test, or the device stopped answering. Advise a backup before anything else. |
| `NEEDS ATTENTION` | Bad sectors, data errors, 90% of the endurance used, a temperature within 5 °C of the limit, a degraded array, errors on record in the file system, a file system that is 95% full, or a volume on several drives without a copy, also while all of them are sound. |
| `HEALTHY` | Every drive calls itself healthy and nothing else is wrong. |
| `HEALTH UNKNOWN` | A drive says nothing: it is virtual, an SD card, most USB sticks or an array of a RAID controller, `smartctl` is missing, or hx was not root. This is not a good sign or a bad one. |

The health comes from `smartctl` (package `smartmontools`). On macOS a part
of it is known without. SD cards and most USB sticks have no health data; only
`--allow-full-test`, which reads all of it, can tell whether it has errors.

### RAID controllers

On Linux, hx looks behind controllers of the driver `megaraid_sas` (MegaRAID,
Dell PERC, Avago, Broadcom). The system sees an array there, such as
`/dev/sda`. It has no health of its own, so hx asks all drives behind its
controller, as root. They have ids such as `megaraid0-8`, which is
`smartctl -x -d megaraid,8 /dev/bus/0`.

The controller does not tell hx which drives an array is on. So drives of other
arrays and spare drives count for the verdict too, and allowed self-tests run on
all of them. Whether an array has lost a drive is not known either: advise the
user to ask the software of the controller, such as `storcli`. hx does not look
behind other controllers; the verdict is then `HEALTH UNKNOWN`.

### JSON report

```json
{
  "schema_version": 1,
  "selected": "dm-1",
  "verdict": "attention",
  "findings": [
    { "verdict": "attention", "subject": "nvme0n1", "text": "91% of its rated endurance is used" }
  ],
  "layers": [
    {
      "id": "dm-1", "name": "my--vg-root", "path": "/dev/mapper/my--vg-root",
      "kind": "lvm", "size": 1999844147200, "parents": ["nvme0n1p3"], "needed_drives": ["nvme0n1"],
      "read_only": false, "degraded": false, "detail": null, "partition": null,
      "filesystem": { "type": "ext4", "label": null, "uuid": "2dd1…", "errors": 0, "bytes_written": 11654908928 },
      "mounts": [
        { "path": "/", "options": "rw,relatime", "total": 1967397240832, "used": 1201308106752, "available": 666077814784 }
      ]
    }
  ],
  "drives": [
    {
      "id": "nvme0n1", "path": "/dev/nvme0n1", "size": 2000398934016,
      "virtual": false, "raid": null, "medium": "ssd", "model": "Samsung SSD 990 PRO 2TB",
      "family": null, "serial": "S7…", "firmware": "4B2QJXD7", "wwn": "eui.0025…",
      "form_factor": null, "bus": "NVMe", "connection": "PCIe 4.0 x4", "standard": "NVMe 2.0",
      "rotation_rpm": null, "logical_sector": 512, "physical_sector": 512,
      "partition_table": "gpt", "removable": false, "trim": true,
      "write_cache": "write back", "scheduler": "none",
      "since_boot": { "bytes_read": 3650722201, "bytes_written": 1610612736, "busy_millis": 10250 },
      "temperature": 41,
      "health": {
        "passed": true, "temperature_limit": 82, "temperature_highest": 63, "power_on_hours": 12798,
        "power_cycles": 25, "unsafe_shutdowns": 10, "wear_percent": 91,
        "spare_percent": 100, "spare_threshold": 10, "bytes_read": 8794518528000,
        "bytes_written": 33588269056000, "media_errors": 0, "grown_defects": null,
        "attributes": [],
        "self_tests": [
          { "name": "Short", "extended": false, "result": "passed", "status": "Completed without error", "hours": 12000, "failed_block": null }
        ]
      },
      "health_error": null
    }
  ],
  "volumes": [
    { "name": "root", "group": "my-vg", "layout": "linear", "data_percent": null, "group_size": 1999844147200, "group_free": 0, "group_devices": 1 }
  ],
  "encryption": [],
  "tests": {
    "level": "lite",
    "speed": {
      "result": "passed", "reason": null, "average": 3435973836,
      "places": [3435973836, null], "failed_reads": 0,
      "latency_median_micros": 80, "latency_p99_micros": 210, "random_reads_per_second": 12300
    },
    "self_tests": [{ "drive": "nvme0n1", "result": "passed", "reason": null }],
    "surface": null, "stuck_at": null
  },
  "notes": []
}
```

- Sizes are bytes, speeds bytes per second, temperatures degrees Celsius.
  `null` means not known or not there.
- `verdict` is `failing`, `attention`, `good` or `unknown`, as in the table
  above. `findings` has the reasons, the worst first. A finding
  that is `good` itself, such as what a RAID controller hides about an array,
  is only good to know.
- `selected` is the `id` of the layer that `DEVICE` names. `layers` has each
  layer after those in its `parents`.
- `needed_drives` has the drives whose failure alone loses the data of the
  layer, also when they are not in `drives`. More than one means that nothing
  is stored twice and any of them takes all of it. It is empty for a mirror,
  and when hx does not know.
- `kind` is `drive`, `partition`, `crypt`, `lvm`, `raid`, `mapped`, `loop`,
  `apfs_container` or `apfs_volume`.
- `partition` has `number`, `purpose`, `label` and `uuid`.
- `medium` is `hdd`, `ssd`, `sd_card`, `flash` or `null`, which it always is for
  a virtual drive and for an array of a RAID controller. `flash` is removable
  memory on USB: a stick, or a card in a reader. Another drive on USB is `null`
  when neither it nor the system says whether it rotates.
- `raid` is `null`, or has `role` and `controller`, a number. The `role` is
  `array` for a drive that a RAID controller made of others, and `physical` for
  a drive behind a controller. A `physical` one is no layer.
- `health` is `null` when nothing is known; `health_error` then may say why.
  `attributes` is for ATA drives; each has `id`, `name`, `value`, `worst`,
  `threshold`, `raw`, `raw_text` and `verdict`.
- `encryption` lists opened encrypted devices with `name`, `cipher` and
  `key_bits`.
- `tests` is `null` unless a test was allowed. `level` is `lite` or `full`.
  `result` is `passed`, `failed` or `not_run`, and `reason` says why. `places`
  are speeds spread evenly from the start of the device to its end, `null`
  where a read failed. `surface` is `null` when it was not needed, else it has
  `result`, `reason`, `bytes_checked`, `places`, `bad_blocks` (byte offsets of
  4 KiB blocks) and `stopped_early`. `stuck_at` is the byte at which the device
  stopped answering, which ends the tests.
- `notes` has what the text output prints as notes; stderr stays empty.

### Exit codes

0 when the device could be read, also for a failing drive: read the verdict.
1 when `DEVICE` is no disk, hx could not become root, an allowed test found
an error, or no allowed test had a result.
