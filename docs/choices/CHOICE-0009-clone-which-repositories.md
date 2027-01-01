# CHOICE-0009: Which repositories are "all" in `hx clone`

- **Status:** pending
- **Question:** Does "all repos" include forks, archived and private repositories? Do GitHub
  organizations and GitLab groups count as profiles?
- **Options:** everything the profile owns; only its own work, without forks; flags for each kind.
- **Chosen:** everything the profile owns, forks and archived ones included, and private ones when
  a token in the environment may see them. GitHub organizations work, because their links look like
  those of users. GitLab groups do not: their subgroups can repeat names and would need directories
  of their own. See [ADR-0017](../adrs/ADR-0017-clone-listing-and-safety.md).
- **If changed:** filters and endpoints are in `crates/hx-clone/src/list.rs`.
