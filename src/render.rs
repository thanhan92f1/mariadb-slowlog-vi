//! Table, JSON and Markdown output in Vietnamese or English.

use std::fmt::Write as _;

use crate::aggregate::{QueryStats, Report};
use crate::timefmt::{format_offset, format_timestamp};

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Format {
    Table,
    Json,
    Markdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Lang {
    Vi,
    En,
}

impl Lang {
    fn pick(self, vi: &'static str, en: &'static str) -> &'static str {
        match self {
            Self::Vi => vi,
            Self::En => en,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct RenderOptions {
    pub lang: Lang,
    /// Offset (seconds) used to display timestamps.
    pub utc_offset: i64,
}

const FINGERPRINT_WIDTH: usize = 60;

pub fn render(report: &Report, format: Format, opts: &RenderOptions) -> String {
    match format {
        Format::Json => {
            let mut json =
                serde_json::to_string_pretty(report).expect("report contains only plain data");
            json.push('\n');
            json
        }
        Format::Table => render_table(report, opts),
        Format::Markdown => render_markdown(report, opts),
    }
}

fn summary_lines(report: &Report, opts: &RenderOptions) -> Vec<String> {
    let l = opts.lang;
    let s = &report.summary;
    let mut lines = vec![
        format!(
            "{}: {}",
            l.pick("Số truy vấn đọc được", "Entries read"),
            s.entries
        ),
        format!(
            "{}: {}  |  {}: {}  |  {}: {:.3}s",
            l.pick("Khớp bộ lọc", "Matched"),
            s.matched,
            l.pick("Mẫu truy vấn", "Fingerprints"),
            s.unique,
            l.pick("Tổng thời gian", "Total time"),
            s.total_time
        ),
    ];
    if let (Some(first), Some(last)) = (s.first_seen, s.last_seen) {
        lines.push(format!(
            "{}: {} → {} ({})",
            l.pick("Khoảng thời gian", "Time range"),
            format_timestamp(first, opts.utc_offset),
            format_timestamp(last, opts.utc_offset),
            format_offset(opts.utc_offset)
        ));
    }
    lines
}

fn headers(lang: Lang) -> [&'static str; 11] {
    [
        "#",
        "ID",
        lang.pick("Số lần", "Count"),
        lang.pick("Tổng (s)", "Total (s)"),
        lang.pick("TB (s)", "Avg (s)"),
        "P95 (s)",
        "Max (s)",
        lang.pick("Dòng quét", "Rows exam."),
        lang.pick("Quét/trả", "Exam/sent"),
        lang.pick("CSDL", "DB"),
        lang.pick("Mẫu truy vấn", "Fingerprint"),
    ]
}

const RIGHT_ALIGNED: [bool; 11] = [
    true, false, true, true, true, true, true, true, true, false, false,
];

fn row(rank: usize, q: &QueryStats) -> Vec<String> {
    vec![
        (rank + 1).to_string(),
        q.id.clone(),
        q.count.to_string(),
        format!("{:.3}", q.total_time),
        format!("{:.3}", q.avg_time),
        format!("{:.3}", q.p95_time),
        format!("{:.3}", q.max_time),
        q.rows_examined.to_string(),
        format!("{:.1}", q.examined_per_sent),
        q.databases.join(","),
        truncate(&q.fingerprint, FINGERPRINT_WIDTH),
    ]
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_owned()
    } else {
        let mut cut: String = s.chars().take(max - 1).collect();
        cut.push('…');
        cut
    }
}

fn render_table(report: &Report, opts: &RenderOptions) -> String {
    let mut out = summary_lines(report, opts).join("\n");
    out.push_str("\n\n");
    if report.queries.is_empty() {
        out.push_str(
            opts.lang
                .pick("Không có truy vấn nào khớp.", "No matching queries."),
        );
        out.push('\n');
        return out;
    }
    let header: Vec<String> = headers(opts.lang).iter().map(|h| (*h).to_owned()).collect();
    let rows: Vec<Vec<String>> = report
        .queries
        .iter()
        .enumerate()
        .map(|(i, q)| row(i, q))
        .collect();
    out.push_str(&format_columns(&header, &rows));
    out
}

fn format_columns(header: &[String], rows: &[Vec<String>]) -> String {
    let mut widths: Vec<usize> = header.iter().map(|h| h.chars().count()).collect();
    for row in rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.chars().count());
        }
    }
    let rule: Vec<String> = widths.iter().map(|w| "-".repeat(*w)).collect();
    let mut out = String::new();
    let lines = std::iter::once(header)
        .chain(std::iter::once(rule.as_slice()))
        .chain(rows.iter().map(Vec::as_slice));
    for line in lines {
        let last = line.len() - 1;
        let cells: Vec<String> = line
            .iter()
            .enumerate()
            .map(|(i, cell)| pad(cell, widths[i], RIGHT_ALIGNED[i], i == last))
            .collect();
        out.push_str(&cells.join("  "));
        out.push('\n');
    }
    out
}

fn pad(cell: &str, width: usize, right: bool, last: bool) -> String {
    let fill = " ".repeat(width.saturating_sub(cell.chars().count()));
    if right {
        format!("{fill}{cell}")
    } else if last {
        cell.to_owned()
    } else {
        format!("{cell}{fill}")
    }
}

fn md_cell(s: &str) -> String {
    s.replace('|', "\\|")
}

fn render_markdown(report: &Report, opts: &RenderOptions) -> String {
    let l = opts.lang;
    let mut out = format!(
        "# {}\n\n",
        l.pick("Báo cáo slow query log", "Slow query log report")
    );
    for line in summary_lines(report, opts) {
        let _ = writeln!(out, "- {line}");
    }
    out.push('\n');
    if report.queries.is_empty() {
        out.push_str(l.pick("Không có truy vấn nào khớp.\n", "No matching queries.\n"));
        return out;
    }
    let header = headers(l);
    let _ = writeln!(out, "| {} |", header.join(" | "));
    let align: Vec<&str> = RIGHT_ALIGNED
        .iter()
        .map(|r| if *r { "---:" } else { "---" })
        .collect();
    let _ = writeln!(out, "| {} |", align.join(" | "));
    for (i, q) in report.queries.iter().enumerate() {
        let mut cells = row(i, q);
        cells[1] = format!("`{}`", cells[1]);
        cells[10] = format!("`{}`", md_cell(&cells[10]));
        let _ = writeln!(out, "| {} |", cells.join(" | "));
    }
    for (i, q) in report.queries.iter().enumerate() {
        out.push('\n');
        markdown_detail(&mut out, i, q, opts);
    }
    out
}

fn markdown_detail(out: &mut String, rank: usize, q: &QueryStats, opts: &RenderOptions) {
    let l = opts.lang;
    let none = l.pick("(không có)", "(none)");
    let join = |v: &[String]| {
        if v.is_empty() {
            none.to_owned()
        } else {
            v.join(", ")
        }
    };
    let seen = |ts: Option<i64>| {
        ts.map_or_else(|| none.to_owned(), |t| format_timestamp(t, opts.utc_offset))
    };
    let _ = writeln!(out, "## {}. `{}`\n", rank + 1, q.id);
    let _ = writeln!(out, "```sql\n{}\n```\n", q.fingerprint);
    let _ = writeln!(
        out,
        "- {}: {}\n- {}: {:.3}s / {:.3}s / {:.3}s / {:.3}s\n- {}: {} / {} / {}\n- {}: {} / {} / {} / {}\n- {}: {}\n- {}: {}\n- {}: {} → {}",
        l.pick("Số lần", "Count"),
        q.count,
        l.pick("Thời gian tổng / TB / P95 / max", "Time total / avg / p95 / max"),
        q.total_time,
        q.avg_time,
        q.p95_time,
        q.max_time,
        l.pick("Dòng trả về / quét / ảnh hưởng", "Rows sent / examined / affected"),
        q.rows_sent,
        q.rows_examined,
        q.rows_affected,
        l.pick(
            "Quét toàn bảng / filesort / bảng tạm trên đĩa / trúng query cache",
            "Full scan / filesort / on-disk temp table / query cache hit"
        ),
        q.full_scan,
        q.filesort,
        q.tmp_table_on_disk,
        q.qc_hits,
        l.pick("CSDL", "Databases"),
        join(q.databases.as_slice()),
        l.pick("Người dùng", "Users"),
        join(q.users.as_slice()),
        l.pick("Lần đầu → lần cuối", "First → last seen"),
        seen(q.first_seen),
        seen(q.last_seen)
    );
    let _ = writeln!(
        out,
        "\n{}:\n\n```sql\n{}\n```",
        l.pick("Lần chạy chậm nhất", "Slowest occurrence"),
        q.sample
    );
    if !q.explain.is_empty() {
        let _ = writeln!(out, "\nEXPLAIN:\n\n```text\n{}\n```", q.explain.join("\n"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncates_by_characters() {
        assert_eq!(truncate("khách hàng", 20), "khách hàng");
        assert_eq!(truncate("khách hàng", 6), "khách…");
    }

    #[test]
    fn pads_columns() {
        assert_eq!(pad("7", 3, true, false), "  7");
        assert_eq!(pad("ab", 4, false, false), "ab  ");
        assert_eq!(pad("ab", 4, false, true), "ab");
    }

    #[test]
    fn escapes_markdown_pipes() {
        assert_eq!(md_cell("a || b"), "a \\|\\| b");
    }
}
