# `hx clean`

## Setup

| Project | Content | Age |
|---------|---------|-----|
| `fresh` | `Cargo.toml`, `src`, `target` | today |
| `stale` | `package.json`, `node_modules` | 400 days |
| `py` | `.venv` with `pyvenv.cfg`, no other file | unknown |
| `nomarker` | `target` without a `Cargo.toml` | today |
| `.hidden/p` | `Cargo.toml`, `target`, in a hidden directory | today |

By default hx lists the first three.

For `--zero-bytes`:

| File | Content | Age |
|------|---------|-----|
| `video/trip.mov` | 200,000 zero bytes | 400 days |
| `photo.jpg` | 1000 zero bytes | today |
| `.hidden.jpg` | 10 zero bytes | today |
| `late.bin` | 200,000 zero bytes, then a one | today |
| `text.txt` | text | today |
| `empty` | nothing | today |
| `p` | `Cargo.toml`, `target`, a project | today |

By default hx lists the first two.

## Scenarios

| Scenario | Expected |
|----------|----------|
| `dry_run_lists_candidates` | The three are listed, nothing is deleted |
| `older_than_keeps_only_stale_projects` | Only `stale` is listed; an unknown age never qualifies |
| `yes_deletes_listed_directories` | The three are gone, everything else stays |
| `hidden_flag_enters_hidden_directories` | `.hidden/p/target` is listed too |
| `default_root_is_current_directory` | Without a path, the current directory is scanned |
| `empty_tree_reports_nothing_to_clean` | "Nothing to clean.", exit 0 |
| `git_tracked_directories_are_skipped` | A directory with tracked files stays, with a note |
| `config_disables_and_adds_rules` | Disabled rules find nothing, added ones do |
| `config_from_environment_is_used` | `HX_CONFIG` names the file |
| `invalid_config_fails` | Exit 1, the message names the file |
| `missing_root_fails` | Exit 1 |
| `without_terminal_requires_a_mode_flag` | Exit 2, nothing is deleted |
| `dry_run_conflicts_with_yes` | Exit 2 |
| `invalid_age_is_usage_error` | Exit 2 |
| `json_requires_mode_flag` | Exit 2, nothing is deleted |
| `json_lists_what_a_dry_run_would_delete` | Status `would_delete`, the largest first, nothing is deleted |
| `json_reports_what_was_deleted` | Status `deleted` and the counts |
| `json_of_an_empty_tree_lists_nothing` | Empty `artifacts` |
| `failed_deletion_is_reported_and_exits_1` | A read-only directory fails, the others are deleted |
| `json_reports_a_failed_deletion` | Status `failed` with the reason, exit 1 |
| `zero_bytes_lists_files_with_their_sizes` | The two are listed with the total, the largest first; no directory is; nothing is deleted |
| `zero_bytes_deletes_only_zero_files` | The two are gone, everything else stays |
| `zero_bytes_respects_hidden_and_age` | `--hidden` adds `.hidden.jpg`; `--older-than` keeps only `trip.mov` |
| `zero_bytes_json_lists_files` | `files` with sizes, status `would_delete`, then `deleted` |
| `zero_bytes_keeps_files_that_git_tracks` | The tracked file stays, with a note |
| `zero_bytes_without_matches_says_so` | "No files with only zero bytes found.", exit 0 |
| `zero_bytes_without_terminal_requires_a_mode_flag` | Exit 2, nothing is deleted |
| `zero_bytes_reports_failed_deletions` | A file in a read-only directory fails, the other is deleted, exit 1 |
| `clean_agents_help_prints_only_clean_section` | The reference of this command only |
