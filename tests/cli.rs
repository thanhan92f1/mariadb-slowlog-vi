//! End-to-end tests of the binary against the sample logs in `tests/fixtures`.

use std::io::Write;
use std::process::{Command, Output, Stdio};

use serde_json::Value;

const MARIADB_LOG: &str = "tests/fixtures/mariadb-11.4-slow.log";
const MARIADB_GZ: &str = "tests/fixtures/mariadb-11.4-slow.log.gz";
const MYSQL_LOG: &str = "tests/fixtures/mysql-8.0-slow.log";

fn command(args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mariadb-slowlog-vi"));
    cmd.args(args).current_dir(env!("CARGO_MANIFEST_DIR"));
    cmd
}

fn stdout(output: Output) -> String {
    assert!(
        output.status.success(),
        "exit {:?}, stderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("utf-8 output")
}

fn run(args: &[&str]) -> String {
    stdout(command(args).output().expect("run binary"))
}

fn json(args: &[&str]) -> Value {
    let mut all = vec!["--format", "json", "--limit", "0"];
    all.extend_from_slice(args);
    serde_json::from_str(&run(&all)).expect("valid JSON")
}

fn fingerprints(report: &Value) -> Vec<&str> {
    report["queries"]
        .as_array()
        .expect("queries array")
        .iter()
        .map(|q| q["fingerprint"].as_str().expect("fingerprint"))
        .collect()
}

#[test]
fn mariadb_log_summary() {
    let report = json(&[MARIADB_LOG]);
    let summary = &report["summary"];
    assert_eq!(summary["entries"], 10);
    assert_eq!(summary["matched"], 10);
    assert_eq!(summary["unique"], 7);
    assert_eq!(summary["total_time"], 11.320173);
    assert_eq!(summary["first_seen"], 1_798_427_730);
    assert_eq!(summary["last_seen"], 1_798_432_800);
}

#[test]
fn mariadb_log_ranked_by_total_time() {
    let report = json(&[MARIADB_LOG]);
    assert_eq!(
        fingerprints(&report),
        [
            "select * from orders where customer_email = ?",
            "select customer_id, sum(total) as doanh_thu from orders group by customer_id",
            "select sleep(?)",
            "select id, name from products where category_id in (?+) order by created_at desc limit ?",
            "update inventory set qty = qty - ? where sku = ?",
            "insert into audit_log(user_id, action, created_at) values (?+)",
            "select count(*) from orders where status = ?",
        ]
    );
    let top = &report["queries"][0];
    assert_eq!(top["count"], 3);
    assert_eq!(top["total_time"], 4.3);
    assert_eq!(top["avg_time"], 1.433333);
    assert_eq!(top["p95_time"], 2.1);
    assert_eq!(top["max_time"], 2.1);
    assert_eq!(top["rows_examined"], 750_000);
    assert_eq!(top["examined_per_sent"], 375_000.0);
    assert_eq!(top["full_scan"], 3);
    assert_eq!(top["users"], serde_json::json!(["app"]));
    assert_eq!(top["databases"], serde_json::json!(["shop"]));
    assert_eq!(
        top["sample"],
        "SELECT * FROM orders WHERE customer_email = 'khong-ton-tai@example.vn';"
    );
    assert_eq!(top["explain"].as_array().map(Vec::len), Some(2));
    let report_query = &report["queries"][1];
    assert_eq!(report_query["tmp_table_on_disk"], 1);
    assert_eq!(report_query["filesort"], 1);
    let sleep = &report["queries"][2];
    assert_eq!(sleep["databases"], serde_json::json!([]));
    assert_eq!(report["queries"][6]["qc_hits"], 1);
}

#[test]
fn sort_and_limit() {
    let report = json(&[MARIADB_LOG, "--sort", "count", "--limit", "2"]);
    let queries = report["queries"].as_array().expect("array");
    assert_eq!(queries.len(), 2);
    assert_eq!(queries[0]["count"], 3);
    assert_eq!(queries[1]["count"], 2);
    let by_ratio = json(&[MARIADB_LOG, "--sort", "ratio"]);
    assert_eq!(by_ratio["queries"][0]["examined_per_sent"], 375_000.0);
}

#[test]
fn filters() {
    let kho = json(&[MARIADB_LOG, "--db", "kho"]);
    assert_eq!(kho["summary"]["matched"], 1);
    assert_eq!(kho["summary"]["entries"], 10);

    let app = json(&[MARIADB_LOG, "--user", "app"]);
    assert_eq!(app["summary"]["matched"], 4);

    let window = json(&[
        MARIADB_LOG,
        "--utc-offset",
        "+07:00",
        "--since",
        "2026-12-28 10:20:00",
        "--until",
        "2026-12-28 11:00",
    ]);
    assert_eq!(window["summary"]["matched"], 5);

    let slow = json(&[MARIADB_LOG, "--min-time", "2"]);
    assert_eq!(slow["summary"]["matched"], 3);
}

#[test]
fn gzip_input_matches_plain_input() {
    assert_eq!(run(&[MARIADB_GZ]), run(&[MARIADB_LOG]));
}

#[test]
fn reads_standard_input() {
    let log =
        std::fs::read(format!("{}/{MARIADB_LOG}", env!("CARGO_MANIFEST_DIR"))).expect("fixture");
    let mut child = command(&["--format", "json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(&log)
        .expect("write");
    let report: Value =
        serde_json::from_str(&stdout(child.wait_with_output().expect("wait"))).expect("json");
    assert_eq!(report["summary"]["entries"], 10);
}

#[test]
fn mysql_log() {
    let report = json(&[MYSQL_LOG]);
    assert_eq!(report["summary"]["entries"], 3);
    assert_eq!(
        fingerprints(&report),
        [
            "select id from orders where created_at >= ? and status = ?",
            "alter table inventory add index idx_sku(sku)",
        ]
    );
    assert_eq!(report["queries"][0]["count"], 2);
    assert_eq!(
        report["queries"][0]["databases"],
        serde_json::json!(["shop"])
    );
    assert_eq!(
        report["queries"][1]["databases"],
        serde_json::json!(["kho"])
    );
    assert_eq!(report["queries"][1]["users"], serde_json::json!(["admin"]));
}

#[test]
fn table_output_in_vietnamese_and_english() {
    let vi = run(&[MARIADB_LOG, "--utc-offset", "+07:00", "-n", "3"]);
    assert!(vi.contains("Số truy vấn đọc được: 10"), "{vi}");
    assert!(
        vi.contains("2026-12-28 10:15:30 → 2026-12-28 11:40:00 (UTC+07:00)"),
        "{vi}"
    );
    assert!(vi.contains("Mẫu truy vấn"), "{vi}");
    assert_eq!(
        vi.lines().filter(|l| l.contains("select ")).count(),
        3,
        "{vi}"
    );

    let en = run(&[MARIADB_LOG, "--lang", "en"]);
    assert!(en.contains("Entries read: 10"), "{en}");
    assert!(en.contains("Fingerprint"), "{en}");
    assert!(!en.lines().any(|l| l.ends_with(' ')), "no trailing spaces");
}

#[test]
fn markdown_output() {
    let md = run(&[
        MARIADB_LOG,
        "--format",
        "markdown",
        "--lang",
        "en",
        "-n",
        "1",
    ]);
    assert!(md.starts_with("# Slow query log report\n"), "{md}");
    assert!(md.contains("| 1 | `"), "{md}");
    assert!(md.contains("## 1. `"), "{md}");
    assert!(
        md.contains(
            "```sql\nSELECT * FROM orders WHERE customer_email = 'khong-ton-tai@example.vn';\n```"
        ),
        "{md}"
    );
    assert!(md.contains("EXPLAIN:"), "{md}");
    let vi = run(&[MARIADB_LOG, "--format", "markdown", "-n", "1"]);
    assert!(vi.starts_with("# Báo cáo slow query log\n"), "{vi}");
    assert!(vi.contains("Lần chạy chậm nhất"), "{vi}");
}

#[test]
fn errors_exit_with_code_2() {
    let missing = command(&["tests/fixtures/khong-co.log"])
        .output()
        .expect("run");
    assert_eq!(missing.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&missing.stderr).starts_with("lỗi: "));

    let bad_time = command(&[MARIADB_LOG, "--since", "hôm qua", "--lang", "en"])
        .output()
        .expect("run");
    assert_eq!(bad_time.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&bad_time.stderr).contains("invalid time"));
}
