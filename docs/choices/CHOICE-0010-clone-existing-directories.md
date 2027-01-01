# CHOICE-0010: When `hx clone` takes a repository for existing

- **Status:** pending
- **Question:** The command skips a repository that exists in the folder. What counts as existing?
- **Options:** any file or directory of that name; a git repository of that name; a git repository
  whose remote is the same.
- **Chosen:** a git repository of that name, whatever its remote is. Anything else of that name is
  left alone too, but reported as failed, because the repository is not there. Comparing remotes
  would trip over HTTPS and SSH addresses, renames and mirrors. See
  [ADR-0017](../adrs/ADR-0017-clone-listing-and-safety.md).
- **If changed:** `clone()` in `crates/hx-clone/src/clone.rs`.
