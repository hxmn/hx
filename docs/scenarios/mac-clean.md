# `hx mac-clean`

Always with `--home` and `--apps`, so that no test touches a real home
directory.

## Setup

Everything is 400 days old, except one cache.

| Entry | Listed by default |
|-------|-------------------|
| Preferences, saved state and support data of `com.gone.editor`, whose app is not installed | as `leftover` |
| Preferences and support data of `com.kept.player`, whose app is installed | no |
| Its cache of 2 MiB | as `cache` |
| Support data of `io.tool.cli`, a tool without an app | no: nothing proves an app |
| Cache of `com.apple.Safari` | no: protected |
| A cache of 100 bytes | no: too small |
| A cache written just now | no: too young |
| A log directory, a DerivedData directory, a `.dmg` | as `log`, `xcode`, `installer` |
| `Downloads/notes.txt` | no |

## Scenarios

| Scenario | Expected |
|----------|----------|
| `dry_run_lists_items_and_deletes_nothing` | The seven items, nothing is deleted |
| `yes_deletes_listed_items_and_nothing_else` | The items are gone, the directories they were in stay |
| `kind_limits_the_listing` | Only the named kinds |
| `older_than_and_min_size_widen_the_listing` | With both at 0, younger and smaller items appear; a larger `--min-size` hides stale items, but no leftover |
| `recent_activity_holds_back_leftovers` | One fresh file of the vendor keeps all its leftovers, with a note |
| `without_installed_apps_leftovers_are_not_searched` | A warning says so, stale items are still listed |
| `config_disables_kinds_and_ignores_names` | `--kind` overrides `disable` |
| `empty_home_reports_nothing_to_clean` | "Nothing to clean.", exit 0 |
| `missing_home_fails`, `home_without_library_fails`, `missing_apps_directory_fails`, `invalid_config_fails` | Exit 1, nothing is deleted |
| `unknown_kind_is_usage_error`, `invalid_size_and_age_are_usage_errors`, `dry_run_conflicts_with_yes`, `home_requires_apps`, `without_terminal_requires_a_mode_flag`, `json_requires_mode_flag` | Exit 2, nothing is deleted |
| `other_systems_need_the_home_flag` | Off macOS, exit 2 without `--home` and `--apps` |
| `json_lists_what_a_dry_run_would_delete` | Status `would_delete`, the largest first |
| `json_reports_what_was_deleted` | Status `deleted` and the counts |
| `json_report_carries_what_the_notes_say` | `fresh_leftovers`, `leftovers_searched`, `warnings` |
| `json_of_an_empty_home_lists_nothing` | Empty `items` |
| `failed_deletion_is_reported_and_exits_1` | A read-only item fails, its reason is printed once |
| `json_reports_a_failed_deletion` | Status `failed` with the reason, exit 1 |
| `mac_clean_agents_help_prints_only_its_section` | The reference of this command only |
