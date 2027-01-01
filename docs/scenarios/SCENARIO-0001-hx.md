# `hx` itself

| Scenario | Expected |
|----------|----------|
| `version_prints_name_and_version` | `--version` prints `hx <version>` |
| `help_prints_usage` | `--help` prints the usage on stdout, exit 0 |
| `no_arguments_prints_help_and_exits_2` | The help is on stderr |
| `changelog_prints_current_section` | `--changelog` prints the section of this version |
| `full_changelog_prints_whole_file` | `--full-changelog` prints `CHANGELOG.md` |
| `changelog_flags_conflict` | Both flags together exit 2 |
| `completion_prints_a_script_for_each_shell` | One script per supported shell |
| `completion_ignores_a_broken_config` | The script is printed although the config file is invalid |
| `completion_rejects_an_unknown_shell` | Exit 2 |
| `agents_help_prints_reference` | `--agents-help` prints the overview and every command |
| `agents_help_needs_no_arguments_of_the_command` | `hx clone --agents-help` prints its section without a link |
