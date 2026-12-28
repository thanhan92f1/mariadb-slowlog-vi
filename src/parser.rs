//! Streaming parser for MariaDB and MySQL slow query logs.
//!
//! The reader yields one [`Entry`] at a time and keeps only the entry being
//! assembled in memory, so multi-gigabyte logs can be processed.

use std::io::{self, BufRead};
use std::mem;

use crate::timefmt::parse_log_time;

/// One statement from the slow log together with its header fields.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Entry {
    /// Unix seconds (from `SET timestamp=` or the last `# Time:` header).
    pub timestamp: Option<i64>,
    pub user: Option<String>,
    pub host: Option<String>,
    pub thread_id: Option<u64>,
    /// Default database (`Schema:` in MariaDB, `use db;` in MySQL).
    pub schema: Option<String>,
    /// MariaDB `QC_hit` (query cache hit).
    pub qc_hit: Option<bool>,
    pub query_time: f64,
    pub lock_time: f64,
    pub rows_sent: u64,
    pub rows_examined: u64,
    pub rows_affected: u64,
    pub bytes_sent: u64,
    pub full_scan: bool,
    pub full_join: bool,
    pub tmp_table: bool,
    pub tmp_table_on_disk: bool,
    pub filesort: bool,
    pub filesort_on_disk: bool,
    /// `# explain:` lines written with `log_slow_verbosity=explain`.
    pub explain: Vec<String>,
    pub query: String,
}

/// Iterator over the entries of a slow log.
pub struct SlowLogReader<R> {
    reader: R,
    utc_offset: i64,
    buf: Vec<u8>,
    pending: Entry,
    body: Vec<String>,
    in_body: bool,
    last_time: Option<i64>,
    current_db: Option<String>,
    finished: bool,
}

impl<R: BufRead> SlowLogReader<R> {
    /// `utc_offset` (seconds) is applied to zone-less `# Time:` headers.
    pub fn new(reader: R, utc_offset: i64) -> Self {
        Self {
            reader,
            utc_offset,
            buf: Vec::with_capacity(4096),
            pending: Entry::default(),
            body: Vec::new(),
            in_body: false,
            last_time: None,
            current_db: None,
            finished: false,
        }
    }

    fn read_line(&mut self) -> io::Result<Option<String>> {
        self.buf.clear();
        if self.reader.read_until(b'\n', &mut self.buf)? == 0 {
            return Ok(None);
        }
        let text = String::from_utf8_lossy(&self.buf);
        Ok(Some(text.trim_end_matches(['\n', '\r']).to_owned()))
    }

    /// Completes the entry being assembled and starts a new one.
    fn take_entry(&mut self) -> Option<Entry> {
        let mut entry = mem::take(&mut self.pending);
        let body = mem::take(&mut self.body);
        self.in_body = false;
        self.pending.timestamp = self.last_time;
        let query = body.join("\n").trim().to_owned();
        if query.is_empty() {
            return None;
        }
        entry.query = query;
        if entry.schema.is_none() {
            entry.schema.clone_from(&self.current_db);
        }
        Some(entry)
    }

    fn apply_header(&mut self, header: &str) {
        if let Some(rest) = header.strip_prefix("Time:") {
            self.last_time = parse_log_time(rest, self.utc_offset);
            self.pending.timestamp = self.last_time;
        } else if let Some(rest) = header.strip_prefix("User@Host:") {
            self.apply_user_host(rest);
        } else if let Some(rest) = header.strip_prefix("explain:") {
            self.pending.explain.push(rest.trim().to_owned());
        } else {
            for (key, value) in key_values(header) {
                self.apply_field(key, value);
            }
        }
    }

    fn apply_user_host(&mut self, rest: &str) {
        let (user_part, host_part) = rest.split_once(" @ ").unwrap_or((rest, ""));
        let user = user_part.split('[').next().unwrap_or_default();
        self.pending.user = non_empty(user);
        let (host_part, id_part) = match host_part.find(" Id:") {
            Some(i) => (&host_part[..i], Some(&host_part[i + 4..])),
            None => (host_part, None),
        };
        let name = host_part.split('[').next().unwrap_or_default();
        let ip = host_part
            .split_once('[')
            .and_then(|(_, r)| r.split(']').next())
            .unwrap_or_default();
        self.pending.host = non_empty(name).or_else(|| non_empty(ip));
        if let Some(id) = id_part {
            self.pending.thread_id = id.trim().parse().ok();
        }
    }

    fn apply_field(&mut self, key: &str, value: &str) {
        if key == "Schema" {
            let db = non_empty(value);
            self.current_db.clone_from(&db);
            self.pending.schema = db;
            return;
        }
        let e = &mut self.pending;
        match key {
            "Thread_id" | "Id" => e.thread_id = value.parse().ok(),
            "QC_hit" => e.qc_hit = Some(is_yes(value)),
            "Query_time" => e.query_time = value.parse().unwrap_or(0.0),
            "Lock_time" => e.lock_time = value.parse().unwrap_or(0.0),
            "Rows_sent" => e.rows_sent = value.parse().unwrap_or(0),
            "Rows_examined" => e.rows_examined = value.parse().unwrap_or(0),
            "Rows_affected" => e.rows_affected = value.parse().unwrap_or(0),
            "Bytes_sent" => e.bytes_sent = value.parse().unwrap_or(0),
            "Full_scan" => e.full_scan = is_yes(value),
            "Full_join" => e.full_join = is_yes(value),
            "Tmp_table" => e.tmp_table = is_yes(value),
            "Tmp_table_on_disk" => e.tmp_table_on_disk = is_yes(value),
            "Filesort" => e.filesort = is_yes(value),
            "Filesort_on_disk" => e.filesort_on_disk = is_yes(value),
            _ => {}
        }
    }

    fn apply_body(&mut self, line: &str) {
        self.in_body = true;
        let trimmed = line.trim();
        if let Some(ts) = parse_set_timestamp(trimmed) {
            self.pending.timestamp = Some(ts);
        } else if let Some(db) = parse_use(trimmed) {
            self.current_db = Some(db.clone());
            self.pending.schema = Some(db);
        } else {
            self.body.push(line.to_owned());
        }
    }
}

impl<R: BufRead> Iterator for SlowLogReader<R> {
    type Item = io::Result<Entry>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.finished {
            return None;
        }
        loop {
            let line = match self.read_line() {
                Ok(Some(line)) => line,
                Ok(None) => {
                    self.finished = true;
                    return self.take_entry().map(Ok);
                }
                Err(err) => {
                    self.finished = true;
                    return Some(Err(err));
                }
            };
            if let Some(header) = line.strip_prefix("# ") {
                let done = if self.in_body {
                    self.take_entry()
                } else {
                    None
                };
                self.apply_header(header.trim_end());
                if let Some(entry) = done {
                    return Some(Ok(entry));
                }
            } else if !line.starts_with('#') && !is_banner(&line) {
                self.apply_body(&line);
            }
        }
    }
}

/// Splits `Key: value  Key2: value2` into pairs; an empty value is allowed.
fn key_values(header: &str) -> Vec<(&str, &str)> {
    let tokens: Vec<&str> = header.split_whitespace().collect();
    let mut pairs = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        match tokens[i].strip_suffix(':') {
            Some(key) => {
                let value = tokens
                    .get(i + 1)
                    .copied()
                    .filter(|t| !t.ends_with(':'))
                    .unwrap_or_default();
                pairs.push((key, value));
                i += if value.is_empty() { 1 } else { 2 };
            }
            None => i += 1,
        }
    }
    pairs
}

fn is_yes(value: &str) -> bool {
    value.eq_ignore_ascii_case("yes")
}

fn non_empty(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_owned())
}

/// Server start-up banner lines that appear after restarts and log rotation.
fn is_banner(line: &str) -> bool {
    (line.contains(", Version: ") && line.trim_end().ends_with("started with:"))
        || line.starts_with("Tcp port:")
        || (line.starts_with("Time ") && line.contains("Id Command"))
}

fn parse_set_timestamp(line: &str) -> Option<i64> {
    let lower = line.to_ascii_lowercase();
    let value = lower.strip_prefix("set timestamp=")?.strip_suffix(';')?;
    value.trim().parse().ok()
}

fn parse_use(line: &str) -> Option<String> {
    let (keyword, rest) = line.split_once(char::is_whitespace)?;
    if !keyword.eq_ignore_ascii_case("use") {
        return None;
    }
    let name = rest.trim().strip_suffix(';')?.trim().trim_matches('`');
    if name.is_empty() || name.contains(char::is_whitespace) {
        return None;
    }
    Some(name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(log: &str) -> Vec<Entry> {
        SlowLogReader::new(log.as_bytes(), 7 * 3_600)
            .collect::<io::Result<Vec<_>>>()
            .expect("in-memory read cannot fail")
    }

    const MARIADB: &str = "\
/usr/sbin/mariadbd, Version: 11.4.4-MariaDB-log (MariaDB Server). started with:
Tcp port: 3306  Unix socket: /run/mysqld/mysqld.sock
Time                 Id Command    Argument
# Time: 261228 10:15:30
# User@Host: app[app] @ localhost [127.0.0.1]
# Thread_id: 12  Schema: shop  QC_hit: No
# Query_time: 1.250000  Lock_time: 0.000120  Rows_sent: 1  Rows_examined: 250000
# Rows_affected: 0  Bytes_sent: 116
# Full_scan: Yes  Full_join: No  Tmp_table: Yes  Tmp_table_on_disk: No
# Filesort: Yes  Filesort_on_disk: No  Merge_passes: 0  Priority_queue: No
#
# explain: id\tselect_type\ttable
# explain: 1\tSIMPLE\torders
#
use shop;
SET timestamp=1798427730;
SELECT *
FROM orders WHERE id = 1;
# User@Host: web[web] @  [192.0.2.5]
# Thread_id: 13  Schema:   QC_hit: Yes
# Query_time: 0.000050  Lock_time: 0.000000  Rows_sent: 1  Rows_examined: 0
SELECT 1;
";

    #[test]
    fn parses_mariadb_entries() {
        let entries = parse(MARIADB);
        assert_eq!(entries.len(), 2);
        let first = &entries[0];
        assert_eq!(first.timestamp, Some(1_798_427_730));
        assert_eq!(first.user.as_deref(), Some("app"));
        assert_eq!(first.host.as_deref(), Some("localhost"));
        assert_eq!(first.thread_id, Some(12));
        assert_eq!(first.schema.as_deref(), Some("shop"));
        assert_eq!(first.qc_hit, Some(false));
        assert!((first.query_time - 1.25).abs() < f64::EPSILON);
        assert_eq!(first.rows_examined, 250_000);
        assert_eq!(first.bytes_sent, 116);
        assert!(first.full_scan && first.tmp_table && first.filesort);
        assert!(!first.tmp_table_on_disk && !first.full_join);
        assert_eq!(
            first.explain,
            ["id\tselect_type\ttable", "1\tSIMPLE\torders"]
        );
        assert_eq!(first.query, "SELECT *\nFROM orders WHERE id = 1;");
    }

    #[test]
    fn inherits_time_and_handles_empty_schema() {
        let second = &parse(MARIADB)[1];
        assert_eq!(second.timestamp, Some(1_798_427_730));
        assert_eq!(second.host.as_deref(), Some("192.0.2.5"));
        assert_eq!(second.schema, None);
        assert_eq!(second.qc_hit, Some(true));
        assert_eq!(second.query, "SELECT 1;");
    }

    #[test]
    fn parses_mysql_entries() {
        let log = "\
# Time: 2026-12-28T03:20:01.123456Z
# User@Host: app[app] @ localhost []  Id:    21
# Query_time: 0.734512  Lock_time: 0.000004 Rows_sent: 3  Rows_examined: 98000
use shop;
SET timestamp=1798428001;
SELECT 2;
# User@Host: app[app] @ localhost []  Id:    22
# Query_time: 0.1  Lock_time: 0 Rows_sent: 0  Rows_examined: 0
SELECT 3;
";
        let entries = parse(log);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].thread_id, Some(21));
        assert_eq!(entries[0].schema.as_deref(), Some("shop"));
        assert_eq!(entries[0].timestamp, Some(1_798_428_001));
        assert_eq!(
            entries[1].schema.as_deref(),
            Some("shop"),
            "database carries over"
        );
        assert_eq!(
            entries[1].timestamp,
            Some(1_798_428_001),
            "# Time carries over"
        );
        assert_eq!(entries[1].thread_id, Some(22));
    }

    #[test]
    fn banner_between_entries_is_not_part_of_query() {
        let log = "\
# Query_time: 1.0  Lock_time: 0 Rows_sent: 0  Rows_examined: 0
SELECT 1;
/usr/sbin/mariadbd, Version: 11.4.4-MariaDB-log (MariaDB Server). started with:
Tcp port: 3306  Unix socket: /run/mysqld/mysqld.sock
Time                 Id Command    Argument
";
        assert_eq!(parse(log)[0].query, "SELECT 1;");
    }

    #[test]
    fn tolerates_invalid_utf8_and_crlf() {
        let mut log = b"# Query_time: 1.0  Lock_time: 0\r\nSELECT '".to_vec();
        log.extend_from_slice(&[0xff, 0xfe]);
        log.extend_from_slice(b"';\r\n");
        let entries: Vec<Entry> = SlowLogReader::new(log.as_slice(), 0)
            .collect::<io::Result<_>>()
            .expect("read");
        assert_eq!(entries[0].query, "SELECT '\u{fffd}\u{fffd}';");
    }

    #[test]
    fn helpers() {
        assert_eq!(
            key_values("Thread_id: 3  Schema:   QC_hit: No"),
            [("Thread_id", "3"), ("Schema", ""), ("QC_hit", "No")]
        );
        assert_eq!(parse_use("USE `kho`;").as_deref(), Some("kho"));
        assert_eq!(parse_use("use a b;"), None);
        assert_eq!(parse_set_timestamp("SET timestamp=42;"), Some(42));
        assert_eq!(parse_set_timestamp("SET timestamp=42, x=1;"), None);
    }
}
