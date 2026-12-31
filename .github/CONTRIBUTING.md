# Contributing to dotori

Thanks for your interest in dotori. One person maintains it in their spare time, so replies can take a few days.

## Before you start

- To report a bug or ask for a feature, open an issue with one of the issue forms.
- To make a large change, open an issue first and describe the change. A short talk first saves you from work that does not fit the design.
- You can write issues and pull requests in English or Korean.

The design documents are in [`docs/`](../docs/README.md) and are written in Korean. Each document records the decisions for one part of dotori. If your change goes against a decision there, say so in the pull request and update the document in the same pull request.

## Set up

dotori uses [mise](https://mise.jdx.dev) to pin the Rust toolchain and the check tools.

1. Install mise.
2. On Linux, install the libraries that GPUI builds against.

	```bash
	sudo apt-get install -y libfontconfig-dev libxkbcommon-dev libxkbcommon-x11-dev libasound2-dev
	```

3. In the repository, install the pinned tools. This also turns on the Git hooks. The `commit-msg` hook checks the commit subject, the `pre-commit` hook checks dependency licenses when you stage a change to `Cargo.toml`, `Cargo.lock`, or `deny.toml`, and the `pre-push` hook runs `mise run quick`.

	```bash
	mise install
	```

## Run the checks

```bash
mise run quick
```

This runs `rustfmt`, `clippy`, the tests, the `ast-grep` rules in `guards/`, and the `xtask` checks. It leaves out the window tests, which drive GPUI windows and take longer. Run them with `mise run window-test` when you change a window.

CI also runs the window tests and the license check of `cargo deny`. On a pull request it checks only the crates and systems your change affects, and the pull request merges only when the `check` job passes.

The checks enforce these rules, so you do not need to remember them:

- Code has no comments. Doc comments are only for public API contracts.
- Unit tests live in a sibling `<name>.test.rs` file.
- Files in the repository do not use en dashes, em dashes, middle dots, or CJK angle and corner brackets.
- Samples, tests, and documents hold made-up values only: no real account, company, address, or conversation. Email addresses use `example.com` or another reserved domain, and Slack workspaces start with `example`.
- Only the entries in `guards/root-entries.txt` can sit at the repository root.
- Each file in `docs/` follows the template in `docs/AGENTS.md`. After you add or rename a document, run `mise run docs` to rebuild the index.

## Open a pull request

- Write the title as a [Conventional Commit](https://www.conventionalcommits.org), for example `fix(window): keep the scroll position after a reply`.
- Keep a pull request to one change. Several small pull requests are easier to review than one large one.
- Fill in the pull request template. Say how you checked the change. For a change to a window, add a screenshot.
- The maintainer squash-merges each pull request, so the title becomes the commit subject on `main`.

## License

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as in the [README](../README.md#license), without any additional terms or conditions.
