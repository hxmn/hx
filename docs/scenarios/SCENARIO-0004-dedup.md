# `hx dedup`

## Setup

- Originals: `2026/photo.jpg` and `notes.txt`.
- Duplicates: a copy of each under another name, the photo in a directory of
  its own, and `unique.txt`.
- For a single directory: `photo.jpg`, newer copies and older copies of it with
  longer paths, two files whose paths have the same length, and `unique.txt`.
- The hash cache is in a temporary `XDG_CACHE_HOME`.

## Scenarios

| Scenario | Expected |
|----------|----------|
| `dry_run_lists_and_changes_nothing` | Two duplicates with their originals, nothing changes |
| `yes_deletes_duplicates_and_emptied_directories` | Both copies and the emptied directory are gone, `unique.txt` and the originals stay |
| `symlink_mode_links_to_the_originals` | The copies are symlinks to the originals |
| `hardlink_mode_shares_the_file_and_is_idempotent` | The copies share the inode; a second run finds nothing and counts them in a note |
| `hashes_are_cached_in_the_cache_home` | The cache file names the copies, but not `unique.txt`: no original has its size |
| `a_broken_cache_is_a_warning` | The run works and replaces the file; the next one has no warning |
| `unique_files_leave_nothing_to_do` | "No duplicates found.", exit 0 |
| `min_size_and_hidden_change_what_is_compared` | Small and hidden files are left out or included |
| `a_missing_directory_is_a_runtime_error` | Exit 1 |
| `overlapping_directories_are_refused`, `unknown_mode_is_a_usage_error` | Exit 2, nothing changes |
| `outside_a_terminal_a_mode_flag_is_required`, `outside_a_terminal_both_directories_are_required`, `json_needs_a_mode_flag_and_both_directories` | Exit 2, nothing changes |
| `json_lists_what_a_dry_run_would_delete` | Canonical paths, status `would_delete` and the counts |
| `json_reports_what_was_done` | After a dry run, with `--mode hardlink`: status `hardlinked`, and every hash came from the cache |
| `single_directory_keeps_the_shortest_path_then_the_oldest` | `photo.jpg` and the older of the two files stay, the others and the emptied directory are gone; a second run finds nothing |
| `single_directory_dry_run_changes_nothing` | Three duplicates with their originals, nothing changes |
| `single_directory_symlinks_to_the_file_that_stays` | The copies are symlinks to `photo.jpg` |
| `single_directory_json_names_it_on_both_sides` | `duplicates` and `originals` are the same directory, and the counts are equal |
| `single_directory_excludes_the_other_flags` | Exit 2, nothing changes |
| `agents_help_prints_only_the_dedup_section` | The reference of this command only |
