# Contributing

Thanks for your interest in improving mariadb-slowlog-vi!

* Open an issue first for larger changes.
* Every behaviour change needs a test. Parser changes should come with a small,
  anonymised log sample in `tests/fixtures/` (never paste production data).
* Run `cargo fmt --all`, `cargo clippy --all-targets -- -D warnings` and
  `cargo test` before opening a pull request.
* Update `CHANGELOG.md` under `[Unreleased]` for user-visible changes.
* Vietnamese and English texts are kept in sync (`README.md`, `README.vi.md`,
  `src/render.rs`).
