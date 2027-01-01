## hx copy and hx move

Copy or move files and directories like `cp -r` and `mv`. With a format, build
new directories and names for them, above all from the date a photo or video
was taken. No file is ever overwritten, and both commands start at once: they
ask nothing and have no `--yes`. Run them with `--dry-run` first.

### Synopsis

```
hx copy [--format-dir <FORMAT>] [--format-filename <FORMAT>] [--hidden]
        [--dry-run] [--json] <SRC>... <DST>
hx move (the same)
```

### Arguments and flags

| Flag | Effect |
|------|--------|
| `SRC` | A file or directory. Repeatable. Directories need no flag. |
| `DST` | The last path: where everything goes. |
| `--format-dir <FORMAT>` | Put each file into this directory below DST, such as `"%YYYY/%YYYY-%MM"`. The directories of SRC are not kept. |
| `--format-filename <FORMAT>` | Rename each file, such as `"%YYYY-%MM-%DD_%name"`. Without `--format-dir`, it stays in its directory relative to SRC. |
| `--hidden` | With a format, also take hidden files and directories (names starting with a dot). Without a format they are always included. |
| `--dry-run`, `-n` | List where everything would go. Changes nothing. |
| `--json` | Print one JSON report on stdout. Needs no other flag. |

Do not run `hx move` unless the user asked for it. There is no undo, but the
JSON report has every old and new path.

### Formats

A format is text with tokens in it. Quote it in a shell.

| Token | Value |
|-------|-------|
| `%YYYY`, `%YY` | Year: `2024`, `24` |
| `%MM` | Month: `03` |
| `%DD` | Day: `15` |
| `%HH` | Hour: `00` to `23` |
| `%mm` | Minute. Needs `%HH`, so that it is not taken for the month |
| `%ss` | Second. Needs `%mm` |
| `%name` | The file name without its extension |
| `%ext` | The extension without the dot; nothing if there is none |
| `%%` | A percent sign |

- Case matters. Anything else after `%` is an invalid invocation (exit code 2).
- `--format-dir` must be a relative path without `..`. `--format-filename`
  cannot contain `/`.
- `--format-filename` keeps the extension by itself, unless the format has
  `%ext`.

### The date of a file

The first of these, named in `date_source`:

1. `metadata`: the time a photo was taken (EXIF `DateTimeOriginal`, then
   `CreateDate`) or a video was made. JPEG, HEIC, AVIF, TIFF, PNG, WebP, several
   RAW formats, MP4, MOV, 3GP, MKV and WebM are read, whatever their extension.
   The time of a photo is that of the camera's clock. Videos have UTC, which
   becomes the time zone of this computer unless the file names an offset.
2. `file_name`: a date in the name, such as `IMG_20240315_142530.jpg`,
   `IMG-20240315-WA0001.jpg` or `Screenshot 2024-03-15 at 14.25.30.png`. Without
   a time it means midnight.
3. `modified`: the modification time, in the time zone of this computer. A note
   says how many files had to use it. For downloads and old copies this is often
   not when they were made: show the user those files.

### Where files go

- Without a format: below DST if that is a directory, else DST is the new name
  and its parent directory must exist. Several SRC need a DST that is a
  directory. `SRC/.` means the content of SRC. Everything is included: hidden
  files, symlinks as symlinks, empty directories.
- With a format: DST is always a directory, created if missing. All files are
  handled, not only photos and videos. Symlinks below SRC are left out and
  counted in a note. If DST is inside SRC, it is not searched.
  SRC and DST may be the same directory, to sort it in place.
- If the name is taken by other content, the file gets a counter before its
  extension: `IMG_1-1.jpg`. This is also so without a format, unlike `cp`.
- If a file with exactly the same content is there, it is skipped, and
  `hx move` leaves the source where it is. So a run can be repeated.
- An existing directory is merged, unlike with `mv`.
- A copy keeps the permissions and the modification time. Of a symlink named as
  SRC, `hx copy` copies what it leads to; `hx move` without a format moves the
  link itself.
- `hx move` renames where it can. Between file systems it copies each file,
  writes it to the disk, and then deletes the source. With a format it removes
  the directories it emptied, but not SRC.

A copy is written as `.hx-<pid>-<number>.tmp` next to its target and then
renamed. Such a file is left over only when hx was killed, and can be deleted.

### Output

A dry run prints the columns `STATUS`, `DATE` and `DATE FROM` (only if a format
uses the date), `SOURCE` and `TARGET`. A real run prints only the last line:
`Copied 12 files (48.0 MiB); 3 skipped (already there); 1 failed.` Notes,
warnings and errors go to stderr.

Exit code 1 means that something failed, could not be read, or is neither file,
directory nor symlink; everything else was still done. It also means that a SRC
or DST cannot be used; then nothing was done and there is no report.

### JSON report

```json
{
  "schema_version": 1,
  "action": "copy",
  "dry_run": false,
  "items": [
    {
      "source": "/home/u/MyPhotos/IMG_0012.jpg",
      "target": "/home/u/SortedPhotos/2024/2024-03/IMG_0012.jpg",
      "kind": "file",
      "size_bytes": 4299161,
      "date": "2024-03-15T14:25:30",
      "date_source": "metadata",
      "status": "copied",
      "error": null
    }
  ],
  "warnings": [
    { "path": "/home/u/MyPhotos/locked", "message": "Permission denied (os error 13)" }
  ],
  "summary": {
    "found": 1, "files": 1, "file_bytes": 4299161, "directories": 0,
    "skipped": 0, "failed": 0, "dated_by_modification": 0,
    "hidden_left_out": 0, "symlinks_left_out": 0
  }
}
```

- `action` is `copy` or `move`. `status` is `would_copy` or `would_move` in a
  dry run, otherwise `copied` or `moved`; or `skipped` or `failed`.
- `kind` is `file`, `symlink` or `directory`. The last is a directory that
  `hx move` renames with everything in it; its files are not listed and its
  `size_bytes` is 0.
- `target` of a `skipped` item is the path that has the same content.
- `date` and `date_source` are `null` unless a format uses the date. `date` has
  no time zone.
- `error` holds the reason for `failed`.
- `summary.files` and `summary.directories` count what was copied or moved, or
  would be.
