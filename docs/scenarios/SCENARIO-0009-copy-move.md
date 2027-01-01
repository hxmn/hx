# `hx copy` and `hx move`

## Setup

- `in/a/IMG_1.JPG` and `in/b/IMG_1.JPG`: two photos with capture dates in their
  metadata, in December 2023.
- `in/IMG-20220704-WA0003.jpg`, with a date in its name only, and `in/.hidden`.
- The time zone is UTC.

## Scenarios

| Scenario | Expected |
|----------|----------|
| `copy_sorts_photos_by_date_and_can_be_repeated` | Directories by year and month, `IMG_1-1.JPG` for the second photo, a note about the hidden file; a second run skips all |
| `move_sorts_photos_and_leaves_what_is_there_already` | The photos move and their emptied directories go; the file whose content was there stays in `in` |
| `a_dry_run_shows_targets_and_changes_nothing` | A table with date, source and target |
| `names_are_built_from_a_format` | New names with the old extension, in the directories of `in` |
| `without_a_format_copy_is_like_cp` | The whole tree with the hidden file; several sources go into a directory |
| `without_a_format_move_is_like_mv` | The directory has the new name |
| `a_file_is_never_overwritten` | `b.txt` stays, the other file becomes `b-1.txt` |
| `a_format_with_a_mistake_is_a_usage_error` | Exit 2 with the reason, nothing changes |
| `paths_that_do_not_fit_are_runtime_errors` | Exit 1, nothing changes |
| `json_reports_every_item` | Status, date and its source, target and counts |
| `agents_help_is_one_section_for_both` | The reference of these commands only |
