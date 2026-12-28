# Changelog

All notable changes to this project are documented in this file.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/)
and the project uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.0] - 2026-12-29

### Added

- Streaming parser for MariaDB (incl. `Thread_id`, `Schema`, `QC_hit`,
  `Rows_affected`, query plan flags and `# explain:` lines) and MySQL 5.7/8.x
  slow logs; start-up banners, CRLF and invalid UTF-8 are tolerated.
- Query fingerprints with stable ids; `IN` lists and multi-row `VALUES` collapse.
- Per-fingerprint count, total/avg/p95/max time, lock time, rows sent/examined/
  affected, examined-per-sent ratio, flag counters, slowest sample with EXPLAIN.
- Sorting (`--sort`), `--limit`, filters `--since`/`--until`/`--db`/`--user`/
  `--min-time`, `--utc-offset`.
- Table, JSON and Markdown output in Vietnamese or English; gzip and stdin input.
- Release binaries for Linux (musl), macOS and Windows with SHA256SUMS.

[Unreleased]: https://github.com/thanhan92f1/mariadb-slowlog-vi/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/thanhan92f1/mariadb-slowlog-vi/releases/tag/v0.1.0
