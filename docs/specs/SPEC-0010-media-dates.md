# Dates in photos and videos

What `hx copy` and `hx move` rely on when they look for the date a file was
made.

## EXIF

- `DateTimeOriginal` (0x9003) is when the photo was taken, `CreateDate`
  (0x9004, in the standard `DateTimeDigitized`) when it was digitized. For a
  digital camera they are the same, for a scan they are not.
- `ModifyDate` (0x0132) changes when software edits the photo. hx does not use
  it.
- All have the form `YYYY:MM:DD HH:MM:SS`, on the clock of the camera, without
  a time zone. `OffsetTimeOriginal` has the offset, if the camera knows it.
- A camera without a clock writes zeros or spaces.

## Videos

- MP4 and MOV have `creation_time` in the `mvhd` box: seconds since 1904-01-01
  UTC. Zero means unknown, and many programs write that. Some cameras write
  their local time there, which cannot be recognised.
- Apple adds `com.apple.quicktime.creationdate`, with an offset.
- Matroska and WebM have `DateUTC`.

## File names

| Written by | Example |
|------------|---------|
| Android cameras | `IMG_20240315_142530.jpg`, `PXL_20240315_142530123.jpg` |
| WhatsApp | `IMG-20240315-WA0001.jpg`, `WhatsApp Image 2024-03-15 at 14.25.30.jpeg` |
| Signal | `signal-2024-03-15-142530.jpg` |
| macOS screenshots | `Screenshot 2024-03-15 at 14.25.30.png` |
| Dropbox | `2024-03-15 14.25.30.jpg` |
