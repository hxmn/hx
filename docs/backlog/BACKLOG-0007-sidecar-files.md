# BACKLOG-0007: Keep sidecar files next to their photo in `hx copy` and `hx move`

Found while the commands were planned. An `.xmp` or `.aae` file has no capture
date of its own, so a format with a date uses its name or modification time and
can put it into another directory than `IMG_0001.HEIC`, which it belongs to. A
counter can part them too. Files of one directory with the same name before the
extension could be handled as a group: one date, one counter.
