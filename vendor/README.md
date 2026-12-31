# Vendored code

Code from other projects that dotori builds but cannot take from crates.io. Keep it as its authors wrote it but for what is said here, and replace it whole when updating.

- `tinyasr`: https://github.com/dkaraush/tinyasr at `c2e03f26442ab2e4b9e14c3919a85eede2f86d84`, Apache-2.0. Only `src`, `LICENSE`, and a shortened `Cargo.toml` are here, because the repository also holds over a gigabyte of models, which Cargo would clone. The C API (`ffi.rs`, `lid/ffi.rs`, the `c-api` feature and `LangInfo::code0`) is left out, since dotori does not use it and `code0` would warn in every build. The version on crates.io is an older one under the GPL, so it must not be used. The models are not here: `crates/voice` downloads them from https://huggingface.co/TelegramMessenger/TinyASR at `0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239`, whose LICENSE and README say Apache-2.0. Revisions before `044d057f3a5b9145c0ffd9a4db7f9353ddf376b7` are under the GPL, so they must not be used.
