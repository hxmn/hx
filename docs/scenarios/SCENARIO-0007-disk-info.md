# `hx disk-info`

## Setup

The first disk of the machine, read without root. Tests of a device and
everything behind `sudo` depend on the machine, so they are covered by unit
tests: on a made-up `/sys`, on made-up output of `diskutil`, `smartctl` and
`lvs`, and on files instead of devices.

## Scenarios

| Scenario | Expected |
|----------|----------|
| `a_disk_is_described_without_root_and_without_colors` | The sections on stdout, no escape codes, exit 0; ends early on a machine without disks |
| `json_is_one_report_and_nothing_else` | The selected layer and its drives, stderr empty |
| `json_never_asks_for_a_drive` | Without a device an error, nothing on stdout |
| `something_that_is_no_disk_is_refused` | A file and a missing path: exit 1, nothing on stdout |
| `without_a_device_and_a_terminal_the_drives_are_not_asked_for` | Exit 2, and the drives are named on stderr; exit 1 on a machine without drives |
| `di_is_short_for_disk_info` | `hx di` is the same command |
| `the_root_helper_stays_hidden_and_refuses_people` | Not in the help, exit 1 when called |
