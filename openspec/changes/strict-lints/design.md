# Design: strictest compiler and lint settings

- **Where.** `[workspace.lints]` in `Cargo.toml`, inherited by every crate, so one
  place defines the standard. `./check` already sets `RUSTFLAGS=-D warnings`, so
  every lint at `warn` fails the check.
- **Groups.** `clippy::all`, `clippy::pedantic` and `clippy::cargo`, each at
  priority -1 so individual lints can override them.
- **Selected nursery lints:** `redundant_clone`, `use_self`, `needless_collect`,
  `significant_drop_in_scrutinee`, `debug_assert_with_mut_call`,
  `iter_on_single_items`, `trait_duplication_in_bounds`. The group as a whole is
  not enabled: `redundant_pub_crate` contradicts rustc's `unreachable_pub`, and
  `missing_const_for_fn` and `significant_drop_tightening` mostly flag style.
- **Selected restriction lints:** `unwrap_used` (outside tests), `dbg_macro`,
  `todo`, `unimplemented`, `str_to_string`, `mem_forget`, `lossy_float_literal`,
  `rest_pat_in_fully_bound_structs`, `verbose_file_reads`.
- **Exceptions.** A lint that is wrong for a line gets `#[expect(..., reason)]`,
  which also fails once the code no longer needs it. Exceptions are not set
  crate-wide.
- **Recovery.** Lint settings only; no runtime effect.
