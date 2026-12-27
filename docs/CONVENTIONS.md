# Rust Engineering Conventions

## Naming

Follow the Rust API Guidelines on naming. The rules below add to them.

1. **One thing, one name.** The same thing has the same name everywhere, and different things
   have different names. Terms are defined in `docs/TERMS.md`; add a new term there before using it.
2. **Names are short and clear.** Aim for one or two words. Three is fine. Four is the limit, and
   only when dropping a word would make the name ambiguous. When short and clear conflict, clear wins.
   - The limit applies to constants, types, fields, variants, functions and parameters.
   - These prefixes do not count toward it: `is_`, `has_`, `as_`, `to_`, `into_`, `from_`, `with_`, `on_`.
   - Abbreviations and single letters are fine for locals, closure parameters and generics, and for
     established ones anywhere: `id`, `x`/`y`, `f` in `fmt`, `cx` for a context. Everywhere else,
     spell the word out.
3. **Function names say what the caller gets.** Use the first form that fits:
   - Constructs: `new`, `with_*`, `from_*`.
   - Converts: `as_` is a free borrow, `to_` does work, `into_` consumes.
   - Handles an event: `on_*`.
   - Answers a yes/no question: a predicate, as in `is_empty`, `has_children`, `contains`.
   - Returns or derives a value cheaply: a noun without `get_`, as in `title()`, `page_url()`.
     A noun promises no I/O and no side effects.
   - Anything else does work or has an effect: start with a verb, as in `write_page`, `parse_title`.
4. **Use words from the domain.** No `utils`, `helpers`, `common` or `misc`. Use `data`, `info`,
   `manager` and the like only when `docs/TERMS.md` defines them as domain terms.
5. **Test names are sentences** describing the behaviour, without a `test_` prefix and with no
   length limit: `empty_title_is_rejected`.
6. **Some names are not ours to choose.**
   - Ported code keeps the name used upstream, recased to Rust conventions.
   - Names read from outside the code are contracts: config keys, JSON keys, keys in `state.json`,
     and the flags clap derives from field names. Rename the Rust side only, and pin the external
     name with `#[serde(rename = "...")]`, `#[arg(long = "...")]` or the equivalent.

## Comments

7. **Avoid comments in code.** Comments do not explain the code; the code explains itself.
   The exceptions:
   - Doc comments (`///`, `//!`) on public items. They say what an item does and when to use it,
     never how it works.
   - A `// SAFETY:` comment on every `unsafe` block, explaining why its preconditions hold.
   - A one-line comment where a technical decision matters, saying why it matters here, with a
     link to the ADR.
   - A one-line comment on a workaround for an external bug, with a link to the upstream issue or
     to `docs/specs`.

## Where everything else goes

| Content | Location |
| --- | --- |
| Term definitions | `docs/TERMS.md` |
| Technical decisions | `docs/adrs` |
| Specifications of external contracts and APIs | `docs/specs` |
| Implementation plans and the overall design | `docs/plans` |
| e2e test scenarios | `docs/scenarios` |
