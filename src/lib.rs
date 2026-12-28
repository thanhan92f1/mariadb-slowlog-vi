//! Parse, fingerprint and aggregate MariaDB/MySQL slow query logs.
//!
//! ```
//! use mariadb_slowlog_vi::aggregate::{Aggregator, Filter, SortKey};
//! use mariadb_slowlog_vi::parser::SlowLogReader;
//!
//! let log = "# Query_time: 1.5  Lock_time: 0  Rows_sent: 1  Rows_examined: 900\nSELECT * FROM t WHERE id = 7;\n";
//! let mut agg = Aggregator::new(Filter::default());
//! for entry in SlowLogReader::new(log.as_bytes(), 0) {
//!     agg.add(entry.unwrap());
//! }
//! let report = agg.finish(SortKey::Total, 10);
//! assert_eq!(report.queries[0].fingerprint, "select * from t where id = ?");
//! ```

pub mod aggregate;
pub mod fingerprint;
pub mod input;
pub mod parser;
pub mod render;
pub mod timefmt;
