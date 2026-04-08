# init4 custom lints

Custom [dylint](https://github.com/trailofbits/dylint) lints for init4 Rust projects.

## Lints

### `bare_instrument_fields`

Detects bare identifiers in `#[instrument(fields(x))]` that silently create
`tracing::field::Empty` span fields instead of capturing the variable value.

Three cases are flagged:

- **Bare param with `skip_all`** - `fields(x)` creates an Empty field instead of
  capturing the parameter. Suggests replacing `skip_all` with a concrete `skip(...)`.
- **Bare param without `skip_all`** - `fields(x)` shadows the auto-captured
  parameter with an Empty value. Suggests removing from `fields()`.
- **Bare non-param, never recorded** - `fields(x)` where `x` is not a parameter
  and no `.record("x", ...)` call exists in the body. The field is permanently Empty.

Fields that are assigned (`x = expr`), format-hinted (`%x`, `?x`), or recorded
via `.record("x", ...)` in the function body are not flagged.

## CI integration

All repos using
[`init4tech/actions`](https://github.com/init4tech/actions) `rust-base.yml`
(or its `rust-library-base` / `rust-bin-base` wrappers) get these lints
automatically. The `dylint` job checks out this repo, builds the lint
libraries, and runs them via `DYLINT_LIBRARY_PATH`.

### Opting out

Add the following to the repo's `Cargo.toml`:

```toml
[workspace.metadata.dylint]
skip = true
```

## Running locally

```sh
rustup toolchain install nightly-2026-03-17 --component rustc-dev --component llvm-tools-preview
cargo install cargo-dylint@5.0.0 dylint-link@5.0.0

# Run in the repo to test:
DYLINT_LIBRARY_PATH=<PATH TO LINTS REPO>/instrument-fields/target/debug \
  cargo +nightly-2026-03-17 dylint --all --no-deps --workspace
```

## Development

```sh
cd instrument-fields
cargo build   # builds the lint .so
cargo test    # runs UI tests
```

Pinned to `nightly-2026-03-17` for compatibility with `dylint_linting` 5.0.0.
