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

## Integrating into a repo

### 1. Add workspace metadata

In the consumer repo's `Cargo.toml`:

```toml
[workspace.metadata.dylint]
libraries = [
    { git = "https://github.com/init4tech/lints", pattern = "instrument-fields" }
]
```

### 2. Add the CI workflow

In `.github/workflows/dylint.yml`:

```yaml
name: dylint

on:
  push:
    branches: [main]
  pull_request:

jobs:
  dylint:
    uses: init4tech/lints/.github/workflows/dylint.yml@main
```

To check specific packages only:

```yaml
jobs:
  dylint:
    uses: init4tech/lints/.github/workflows/dylint.yml@main
    with:
      packages: "my-crate other-crate"
```

### Running locally

```sh
rustup toolchain install nightly-2026-03-17 --component rustc-dev --component llvm-tools-preview
cargo install cargo-dylint@5.0.0 dylint-link@5.0.0

# If using workspace metadata:
cargo +nightly-2026-03-17 dylint --all --workspace

# Or with a local checkout of the lints repo:
DYLINT_LIBRARY_PATH=<PATH TO REPO>/instrument-fields/target/debug \
  cargo +nightly-2026-03-17 dylint --all --no-deps --workspace
```

## Development

```sh
cd instrument-fields
cargo build   # builds the lint .so
cargo test    # runs UI tests
```

Pinned to `nightly-2026-03-17` for compatibility with `dylint_linting` 5.0.0.
