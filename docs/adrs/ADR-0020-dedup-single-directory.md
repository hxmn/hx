# ADR-0020: How `hx dedup <DIR>` removes duplicates inside one directory

- Status: provisional
- Date: 2027-01-01

## Context

ADR-0008 compares two places and left out comparing files of one place with
each other. The owner now wants that too: given one directory, `hx dedup` walks
it and removes duplicates. Of several files with the same content, the one with
the shortest path stays, and among those the oldest.

## Decision

### Invocation

The directory is an argument: `hx dedup <DIR>`. It cannot be combined with
`--duplicates` or `--originals`, whose meaning does not change, so
`--duplicates` alone is still incomplete
([CHOICE-0018](../choices/CHOICE-0018-dedup-single-directory-argument.md)).

### Which file stays

Files with the same content form a group. Its original is the file with

1. the shortest path, counted in characters
   ([CHOICE-0019](../choices/CHOICE-0019-dedup-shortest-path.md));
2. then the earliest modification time. A time that is unknown or before 1970
   counts as the latest;
3. then the first path in sorted order, so that two runs agree.

Every other file of the group is a duplicate of that original. An original is
never a duplicate itself, so one file of each group always stays.

### Everything else

It is as in ADR-0008: what is compared, the hash cache, the check byte for byte
right before a change, the modes, the removal of emptied directories and the
questions. Only files whose size occurs more than once are read. A hard link to
the original is left out and counted.

In the JSON report `duplicates` is the directory and `originals` holds the same
directory, so the schema does not change. Both file counts are the number of
files compared.

## Consequences

- Identical files can be there on purpose: in projects, in app bundles, in
  backups. hx cannot tell. The help says so, and the list and the checklist are
  there to sort them out.
- The modification time is not the time of creation. A copy made with its times
  kept is as old as its source, and then the path decides.

## Alternatives considered

- The creation time as the age: not every file system has it, and copying a
  tree sets it to the time of the copy.
- Allowing `--duplicates` and `--originals` to be the same directory: a
  mistyped command would then delete files instead of being refused.
