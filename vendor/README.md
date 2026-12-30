# Vendored code

Code from other projects that dotori builds but cannot take from crates.io. Keep it as its authors wrote it, and replace it whole when updating.

- `tinyasr`: https://github.com/dkaraush/tinyasr at `c2e03f26442ab2e4b9e14c3919a85eede2f86d84`, Apache-2.0. Only `src`, `LICENSE`, and a shortened `Cargo.toml` are here, because the repository also holds over a gigabyte of models, which Cargo would clone. The version on crates.io is an older one under the GPL, so it must not be used.
