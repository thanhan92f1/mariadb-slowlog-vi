# Security policy

## Supported versions

Only the latest released version receives fixes.

## Reporting a vulnerability

Please do **not** open a public issue for security problems. Report them
privately through GitHub's
[private vulnerability reporting](https://github.com/thanhan92f1/mariadb-slowlog-vi/security/advisories/new)
("Security" tab, "Report a vulnerability"). You can expect an initial answer
within a week.

mariadb-slowlog-vi only reads files. A crash, hang or unbounded memory use on a
crafted log file is considered a security issue. Slow logs contain query text
and therefore possibly personal data: share reports (`--format markdown/json`)
with care.
