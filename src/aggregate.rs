//! Filtering and per-fingerprint aggregation.

use std::collections::{BTreeSet, HashMap};

use serde::Serialize;

use crate::fingerprint::{fingerprint, fingerprint_id};
use crate::parser::Entry;

/// Which entries are counted. Time bounds are Unix seconds: `since <= t < until`.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub since: Option<i64>,
    pub until: Option<i64>,
    pub db: Option<String>,
    pub user: Option<String>,
    pub min_time: f64,
}

impl Filter {
    pub fn matches(&self, entry: &Entry) -> bool {
        if entry.query_time < self.min_time {
            return false;
        }
        if self.since.is_some() || self.until.is_some() {
            let Some(ts) = entry.timestamp else {
                return false;
            };
            if self.since.is_some_and(|s| ts < s) || self.until.is_some_and(|u| ts >= u) {
                return false;
            }
        }
        name_matches(self.db.as_deref(), entry.schema.as_deref())
            && name_matches(self.user.as_deref(), entry.user.as_deref())
    }
}

fn name_matches(wanted: Option<&str>, actual: Option<&str>) -> bool {
    wanted.is_none_or(|w| actual.is_some_and(|a| a.eq_ignore_ascii_case(w)))
}

/// Metric used to rank fingerprints (descending).
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum SortKey {
    Total,
    Avg,
    P95,
    Max,
    Count,
    RowsExamined,
    Ratio,
}

impl SortKey {
    fn value(self, q: &QueryStats) -> f64 {
        match self {
            Self::Total => q.total_time,
            Self::Avg => q.avg_time,
            Self::P95 => q.p95_time,
            Self::Max => q.max_time,
            Self::Count => q.count as f64,
            Self::RowsExamined => q.rows_examined as f64,
            Self::Ratio => q.examined_per_sent,
        }
    }
}

/// Aggregated statistics of one fingerprint.
#[derive(Debug, Clone, Serialize)]
pub struct QueryStats {
    pub id: String,
    pub fingerprint: String,
    pub count: u64,
    pub total_time: f64,
    pub avg_time: f64,
    pub p95_time: f64,
    pub max_time: f64,
    pub lock_time: f64,
    pub rows_sent: u64,
    pub rows_examined: u64,
    pub rows_affected: u64,
    /// Rows examined per row sent (rows sent counted as at least 1).
    pub examined_per_sent: f64,
    pub full_scan: u64,
    pub filesort: u64,
    pub tmp_table_on_disk: u64,
    pub qc_hits: u64,
    pub first_seen: Option<i64>,
    pub last_seen: Option<i64>,
    pub databases: Vec<String>,
    pub users: Vec<String>,
    /// The slowest occurrence.
    pub sample: String,
    /// `# explain:` lines of the slowest occurrence.
    pub explain: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub entries: u64,
    pub matched: u64,
    pub unique: usize,
    pub total_time: f64,
    pub first_seen: Option<i64>,
    pub last_seen: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub summary: Summary,
    pub queries: Vec<QueryStats>,
}

#[derive(Debug, Default)]
struct Group {
    fingerprint: String,
    times: Vec<f64>,
    lock_time: f64,
    rows_sent: u64,
    rows_examined: u64,
    rows_affected: u64,
    full_scan: u64,
    filesort: u64,
    tmp_disk: u64,
    qc_hits: u64,
    first_seen: Option<i64>,
    last_seen: Option<i64>,
    databases: BTreeSet<String>,
    users: BTreeSet<String>,
    sample: String,
    sample_time: f64,
    explain: Vec<String>,
}

impl Group {
    fn add(&mut self, entry: Entry) {
        self.times.push(entry.query_time);
        self.lock_time += entry.lock_time;
        self.rows_sent += entry.rows_sent;
        self.rows_examined += entry.rows_examined;
        self.rows_affected += entry.rows_affected;
        self.full_scan += u64::from(entry.full_scan);
        self.filesort += u64::from(entry.filesort);
        self.tmp_disk += u64::from(entry.tmp_table_on_disk);
        self.qc_hits += u64::from(entry.qc_hit == Some(true));
        widen(&mut self.first_seen, &mut self.last_seen, entry.timestamp);
        if let Some(db) = entry.schema {
            self.databases.insert(db);
        }
        if let Some(user) = entry.user {
            self.users.insert(user);
        }
        if self.times.len() == 1 || entry.query_time > self.sample_time {
            self.sample_time = entry.query_time;
            self.sample = entry.query;
            self.explain = entry.explain;
        }
    }

    fn into_stats(mut self) -> QueryStats {
        self.times.sort_by(f64::total_cmp);
        let count = self.times.len();
        let total: f64 = self.times.iter().sum();
        QueryStats {
            id: fingerprint_id(&self.fingerprint),
            count: count as u64,
            total_time: round6(total),
            avg_time: round6(total / count.max(1) as f64),
            p95_time: round6(percentile(&self.times, 95.0)),
            max_time: round6(self.times.last().copied().unwrap_or(0.0)),
            lock_time: round6(self.lock_time),
            rows_sent: self.rows_sent,
            rows_examined: self.rows_examined,
            rows_affected: self.rows_affected,
            examined_per_sent: round2(self.rows_examined as f64 / self.rows_sent.max(1) as f64),
            full_scan: self.full_scan,
            filesort: self.filesort,
            tmp_table_on_disk: self.tmp_disk,
            qc_hits: self.qc_hits,
            first_seen: self.first_seen,
            last_seen: self.last_seen,
            databases: self.databases.into_iter().collect(),
            users: self.users.into_iter().collect(),
            fingerprint: self.fingerprint,
            sample: self.sample,
            explain: self.explain,
        }
    }
}

fn widen(first: &mut Option<i64>, last: &mut Option<i64>, ts: Option<i64>) {
    if let Some(ts) = ts {
        *first = Some(first.map_or(ts, |f| f.min(ts)));
        *last = Some(last.map_or(ts, |l| l.max(ts)));
    }
}

/// Nearest-rank percentile of an ascending slice.
pub fn percentile(sorted: &[f64], pct: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = (pct / 100.0 * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

fn round6(x: f64) -> f64 {
    (x * 1e6).round() / 1e6
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// Streams entries in and produces a [`Report`].
#[derive(Debug, Default)]
pub struct Aggregator {
    filter: Filter,
    groups: HashMap<String, Group>,
    entries: u64,
    matched: u64,
    total_time: f64,
    first_seen: Option<i64>,
    last_seen: Option<i64>,
}

impl Aggregator {
    pub fn new(filter: Filter) -> Self {
        Self {
            filter,
            ..Self::default()
        }
    }

    pub fn add(&mut self, entry: Entry) {
        self.entries += 1;
        if !self.filter.matches(&entry) {
            return;
        }
        self.matched += 1;
        self.total_time += entry.query_time;
        widen(&mut self.first_seen, &mut self.last_seen, entry.timestamp);
        let fp = fingerprint(&entry.query);
        self.groups
            .entry(fp.clone())
            .or_insert_with(|| Group {
                fingerprint: fp,
                ..Group::default()
            })
            .add(entry);
    }

    /// Ranks fingerprints by `sort` (ties by id) and keeps `limit` (0 = all).
    pub fn finish(self, sort: SortKey, limit: usize) -> Report {
        let unique = self.groups.len();
        let mut queries: Vec<QueryStats> =
            self.groups.into_values().map(Group::into_stats).collect();
        queries.sort_by(|a, b| {
            sort.value(b)
                .total_cmp(&sort.value(a))
                .then_with(|| a.id.cmp(&b.id))
        });
        if limit > 0 {
            queries.truncate(limit);
        }
        Report {
            summary: Summary {
                entries: self.entries,
                matched: self.matched,
                unique,
                total_time: round6(self.total_time),
                first_seen: self.first_seen,
                last_seen: self.last_seen,
            },
            queries,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(query: &str, time: f64, ts: i64, db: &str, user: &str) -> Entry {
        Entry {
            query: query.to_owned(),
            query_time: time,
            timestamp: Some(ts),
            schema: Some(db.to_owned()),
            user: Some(user.to_owned()),
            rows_examined: 1_000,
            rows_sent: 10,
            ..Entry::default()
        }
    }

    #[test]
    fn percentile_nearest_rank() {
        let v: Vec<f64> = (1..=20).map(f64::from).collect();
        assert_eq!(percentile(&v, 95.0), 19.0);
        assert_eq!(percentile(&v, 100.0), 20.0);
        assert_eq!(percentile(&[3.0], 95.0), 3.0);
        assert_eq!(percentile(&[], 95.0), 0.0);
    }

    #[test]
    fn groups_by_fingerprint_and_keeps_slowest_sample() {
        let mut agg = Aggregator::new(Filter::default());
        agg.add(entry(
            "SELECT * FROM t WHERE id = 1",
            1.0,
            100,
            "shop",
            "app",
        ));
        agg.add(entry("select * from t where id=2", 3.0, 200, "shop", "web"));
        agg.add(entry("SELECT 1", 0.5, 150, "kho", "app"));
        let report = agg.finish(SortKey::Total, 0);
        assert_eq!(report.summary.entries, 3);
        assert_eq!(report.summary.unique, 2);
        assert_eq!(report.summary.total_time, 4.5);
        assert_eq!(report.summary.first_seen, Some(100));
        assert_eq!(report.summary.last_seen, Some(200));
        let top = &report.queries[0];
        assert_eq!(top.fingerprint, "select * from t where id = ?");
        assert_eq!(top.count, 2);
        assert_eq!(top.avg_time, 2.0);
        assert_eq!(top.max_time, 3.0);
        assert_eq!(top.sample, "select * from t where id=2");
        assert_eq!(top.users, ["app", "web"]);
        assert_eq!(top.examined_per_sent, 100.0);
    }

    #[test]
    fn filters_by_time_db_user_and_min_time() {
        let filter = Filter {
            since: Some(100),
            until: Some(200),
            db: Some("SHOP".to_owned()),
            user: Some("app".to_owned()),
            min_time: 0.1,
        };
        assert!(filter.matches(&entry("q", 1.0, 100, "shop", "app")));
        assert!(!filter.matches(&entry("q", 1.0, 200, "shop", "app")));
        assert!(!filter.matches(&entry("q", 1.0, 150, "kho", "app")));
        assert!(!filter.matches(&entry("q", 1.0, 150, "shop", "web")));
        assert!(!filter.matches(&entry("q", 0.05, 150, "shop", "app")));
        let undated = Entry {
            timestamp: None,
            ..entry("q", 1.0, 0, "shop", "app")
        };
        assert!(!filter.matches(&undated));
    }

    #[test]
    fn sorts_and_limits() {
        let mut agg = Aggregator::new(Filter::default());
        for _ in 0..5 {
            agg.add(entry("SELECT a FROM x", 0.1, 1, "d", "u"));
        }
        agg.add(entry("SELECT b FROM y", 2.0, 1, "d", "u"));
        let by_count = agg.finish(SortKey::Count, 1);
        assert_eq!(by_count.queries.len(), 1);
        assert_eq!(by_count.queries[0].fingerprint, "select a from x");
    }
}
