# CHOICE-0011: How git gets the password of a private repository after `hx clone`

- **Status:** pending
- **Question:** `hx clone` finds private repositories with the login of `gh` or `glab`. Cloned over
  HTTPS, they need that login again for every pull and push. Who gives it to git?
- **Options:** a setting in the clone that lets git ask `gh` or `glab`; only for the clone itself,
  as `gh repo clone` does; SSH for private repositories.
- **Chosen:** the setting, only in private repositories and only for the host of the profile.
  Without it, `hx pull` would fail on them right after. No secret is stored. See
  [ADR-0017](../adrs/ADR-0017-clone-listing-and-safety.md).
- **If changed:** `helper_config()` in `crates/hx-clone/src/clone.rs`.
