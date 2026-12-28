> **English** | [Tiếng Việt](README.vi.md)

# mariadb-slowlog-vi

[![CI](https://github.com/thanhan92f1/mariadb-slowlog-vi/actions/workflows/ci.yml/badge.svg)](https://github.com/thanhan92f1/mariadb-slowlog-vi/actions/workflows/ci.yml)

> An independent personal project. Not an official product of, and not endorsed by,
> the MariaDB Foundation or MariaDB plc. MariaDB is a trademark of MariaDB plc / MariaDB Foundation.

A fast, single-binary summariser for **MariaDB and MySQL slow query logs**. It
groups statements by *fingerprint* (literals replaced by `?`, `IN (...)` lists
and multi-row `VALUES` collapsed), then ranks them by total, average, p95 or
maximum time, execution count, rows examined or the rows examined / rows sent
ratio. Output is a terminal table, JSON or Markdown, with labels in Vietnamese
(default) or English.

* Understands the MariaDB extras: `Thread_id`, `Schema`, `QC_hit`,
  `Rows_affected`, `Bytes_sent`, `Full_scan`, `Filesort`,
  `Tmp_table_on_disk`… and the `# explain:` lines written with
  `log_slow_verbosity=explain`.
* Also reads the MySQL 5.7 / 8.x format (`# Time: 2026-12-28T03:20:01Z`,
  `Id:` in `User@Host`, `use db;`).
* Streams the input: memory grows with the number of distinct fingerprints, not
  with the size of the log. Gzip input (`slow.log.1.gz`) is detected
  automatically; `-` reads standard input.
* Filters: time window, database, user, minimum query time.

## Install

Download a binary for Linux (static musl), macOS or Windows from the
[releases page](https://github.com/thanhan92f1/mariadb-slowlog-vi/releases)
and check it against `SHA256SUMS`, or build with Rust 1.82+:

```sh
cargo install --git https://github.com/thanhan92f1/mariadb-slowlog-vi --tag v0.1.0
```

## Quick start

Enable the slow log (MariaDB 10.11 / 11.4):

```sql
SET GLOBAL slow_query_log_file = '/var/log/mysql/slow.log';
SET GLOBAL long_query_time = 0.5;            -- seconds
SET GLOBAL log_slow_verbosity = 'query_plan,explain';
SET GLOBAL slow_query_log = 1;
```

Then summarise it:

```console
$ mariadb-slowlog-vi /var/log/mysql/slow.log --lang en --utc-offset +07:00 -n 3
Entries read: 10
Matched: 10  |  Fingerprints: 7  |  Total time: 11.320s
Time range: 2026-12-28 10:15:30 → 2026-12-28 11:40:00 (UTC+07:00)

#  ID                Count  Total (s)  Avg (s)  P95 (s)  Max (s)  Rows exam.  Exam/sent  DB    Fingerprint
-  ----------------  -----  ---------  -------  -------  -------  ----------  ---------  ----  -----------
1  …                     3      4.300    1.433    2.100    2.100      750000   375000.0  shop  select * from orders where customer_email = ?
…
```

Try it on the sample logs shipped in `tests/fixtures/`.

## Usage

```text
mariadb-slowlog-vi [OPTIONS] [FILES]...

  FILES                    slow log files, plain or .gz; "-" = stdin (default)
  -f, --format <FMT>       table (default) | json | markdown
  -s, --sort <KEY>         total (default) | avg | p95 | max | count | rows-examined | ratio
  -n, --limit <N>          fingerprints to show, 0 = all (default 10)
      --since <TIME>       entries at or after TIME
      --until <TIME>       entries before TIME
      --utc-offset <OFF>   server UTC offset, e.g. +07:00 (default +00:00)
      --db <NAME>          only this default database (Schema)
      --user <NAME>        only this user
      --min-time <SEC>     ignore faster entries
      --lang <vi|en>       language of table/Markdown output (default vi)
```

`TIME` is `YYYY-MM-DD`, `YYYY-MM-DD HH:MM[:SS]` (also with `T`), optionally with
`Z` or `±HH:MM`, or `@<unix seconds>`.

### Time zones

Every MariaDB entry has `SET timestamp=<unix seconds>;`, which is used when
present. The `# Time:` header of MariaDB is in the **server's local time**
without a zone, so pass `--utc-offset` (for example `+07:00` for Vietnam) to
interpret it correctly; the same offset applies to `--since`/`--until` and to
times printed in table/Markdown output. JSON always contains Unix seconds.

### Metrics

| field | meaning |
|---|---|
| `count` | executions |
| `total_time`, `avg_time`, `max_time` | seconds |
| `p95_time` | 95th percentile, nearest-rank method |
| `examined_per_sent` | rows examined / rows sent (rows sent counted as at least 1); a high value usually means a missing or unselective index |
| `full_scan`, `filesort`, `tmp_table_on_disk`, `qc_hits` | how many executions had the MariaDB flag set |
| `sample`, `explain` | the slowest execution and its `# explain:` lines |

`id` is a stable 64-bit FNV-1a hash of the fingerprint, so you can track a
query across days and machines.

## Library

The crate also exposes `parser::SlowLogReader` (an iterator of entries),
`fingerprint::fingerprint` and `aggregate::Aggregator`; see the example in
`src/lib.rs`.

## Development

```sh
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test
```

CI also starts MariaDB 10.11 and 11.4 containers, produces a real slow log with
`log_slow_verbosity=explain` and checks the summary.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or
[MIT](LICENSE-MIT) at your option.
