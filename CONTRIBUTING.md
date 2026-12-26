# Contributing to Layerwork

Have a question about a print, an idea for a tool or a change in mind? Talk to the maintainer in [#layerwork:matrix.org](https://matrix.to/#/%23layerwork:matrix.org). For a reproducible problem or a feature proposal, [open an issue](https://github.com/mahaker1219/layerwork/issues/new/choose). A short description of what you were trying to make helps others understand the problem.

Please follow our [code of conduct](CODE_OF_CONDUCT.md). If a problem could expose private data or compromise a computer, use the [security reporting instructions](SECURITY.md).

## Set up a checkout

1. Fork the repository, clone your fork and create a branch for the change.
2. Follow the [source build guide](docs/testing.md#build-from-source) for Ubuntu or the [platform guides](docs/releases.md#build-for-a-single-platform) for macOS and Windows. Rustup reads the pinned toolchain from the repository.
3. [Enable the staged secret check](docs/secrets.md) before committing. If you already manage Git hooks, use the documented install-only option.
4. Try the [desktop walkthrough](docs/testing.md#check-the-desktop-in-five-minutes) with an isolated blank project. You can run it without a printer or a ChatGPT account.

## Check your change

Start with a test that exercises the behavior you changed. For Rust changes, run the standard workspace checks from the repository root.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked --no-fail-fast
```

For dependency changes, include the lockfile, run `python3 scripts/update-licenses.py` and review the resulting inventory and required notices. For installer changes, run the [packaging checks](docs/releases.md#build-for-a-single-platform). Some integration tests require extra tools. The [test guide](docs/testing.md) covers those separately.

## Send a pull request

Explain what users will see before and after your change. Link the relevant issue, describe how you tested the change and mention any platforms or checks you could not run. Add a regression test when practical and update the affected guide.

Keep private details out of titles. When [Matrix notifications](docs/releases.md#matrix-notifications) are enabled, the room receives the title, status and link for public issues and pull requests.

Use small, synthetic test files. Record the source, license and required credit for any material you have permission to redistribute. Share only sanitized screenshots and error messages. [Debug logs can contain private chat text](docs/debug-logs.md#share-only-what-you-choose).

Contributions to the software are submitted under the [Apache License, Version 2.0](LICENSE). Assets and third-party components can have separate terms. See the [notices](NOTICE) and [asset guide](docs/licenses/README.md).
