# Contributing to 0xTerm

0xTerm is distributed under the **xTerm Non-Commercial License 1.0** (see
`LICENSE`). Contributions are accepted under the same license, and all copies
or derivative works must preserve attribution to **toxxxaka (AK)** and
<https://0x870x4k3r.tech/>. Commercial use requires prior written permission
from the author.

## Development setup

- Install Rust 1.100.1 with `rustfmt` and `clippy` (`rust-toolchain.toml`
  pins the channel).
- Keep platform-specific behavior behind the abstractions in
  `crates/core/src/platform.rs`, `crates/core/src/transport.rs` and the
  daemon/client boundary. Avoid scattering new `cfg(...)` blocks across UI
  code.
- Do not modify user shell startup files, clipboard behavior or security
  policies without explicit discussion.

## Checks before opening a pull request

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked -- --test-threads=1
scripts/check-version.sh
```

When changing packaging or CI, also run the relevant local checks from
`docs/building.md`, validate `packaging/linux/0xterm.desktop` with
`desktop-file-validate`, and describe exactly which verification levels were
actually exercised (compilation, package build, install, runtime, GUI).

## Versioning

Update `[workspace.package].version` in the root `Cargo.toml` only, refresh
`Cargo.lock`, and keep packaging templates on placeholders. Release tags must
be `v<version>` and match the workspace version.
