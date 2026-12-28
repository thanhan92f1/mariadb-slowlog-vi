use std::io::{self, Write};
use std::process::ExitCode;

use clap::Parser;
use mariadb_slowlog_vi::aggregate::{Aggregator, Filter, SortKey};
use mariadb_slowlog_vi::input::open_input;
use mariadb_slowlog_vi::parser::SlowLogReader;
use mariadb_slowlog_vi::render::{render, Format, Lang, RenderOptions};
use mariadb_slowlog_vi::timefmt::{parse_datetime, parse_offset};

/// Summarise MariaDB/MySQL slow query logs by query fingerprint.
#[derive(Debug, Parser)]
#[command(name = "mariadb-slowlog-vi", version, args_override_self = true)]
struct Cli {
    /// Slow log files, plain or gzip. `-` reads standard input.
    #[arg(default_value = "-")]
    files: Vec<String>,
    /// Output format.
    #[arg(short, long, value_enum, default_value_t = Format::Table)]
    format: Format,
    /// Metric used to rank fingerprints.
    #[arg(short, long, value_enum, default_value_t = SortKey::Total)]
    sort: SortKey,
    /// Number of fingerprints to show (0 = all).
    #[arg(short = 'n', long, default_value_t = 10)]
    limit: usize,
    /// Only entries at or after this time (`YYYY-MM-DD[ HH:MM[:SS]]` or `@epoch`).
    #[arg(long)]
    since: Option<String>,
    /// Only entries before this time.
    #[arg(long)]
    until: Option<String>,
    /// Server UTC offset for `# Time:` headers, --since/--until and output.
    #[arg(long, default_value = "+00:00", value_parser = offset_arg, allow_hyphen_values = true)]
    utc_offset: i64,
    /// Only this default database (schema).
    #[arg(long)]
    db: Option<String>,
    /// Only this user.
    #[arg(long)]
    user: Option<String>,
    /// Ignore entries faster than this many seconds.
    #[arg(long, default_value_t = 0.0)]
    min_time: f64,
    /// Language of table and Markdown output.
    #[arg(long, value_enum, default_value_t = Lang::Vi)]
    lang: Lang,
}

fn offset_arg(s: &str) -> Result<i64, String> {
    parse_offset(s).ok_or_else(|| format!("invalid UTC offset `{s}` (expected +HH:MM)"))
}

fn time_bound(value: Option<&str>, offset: i64) -> Result<Option<i64>, String> {
    value
        .map(|v| parse_datetime(v, offset).ok_or_else(|| format!("invalid time `{v}`")))
        .transpose()
}

fn run(cli: &Cli) -> Result<String, String> {
    let filter = Filter {
        since: time_bound(cli.since.as_deref(), cli.utc_offset)?,
        until: time_bound(cli.until.as_deref(), cli.utc_offset)?,
        db: cli.db.clone(),
        user: cli.user.clone(),
        min_time: cli.min_time,
    };
    let mut aggregator = Aggregator::new(filter);
    for path in &cli.files {
        let reader = open_input(path).map_err(|e| format!("{path}: {e}"))?;
        for entry in SlowLogReader::new(reader, cli.utc_offset) {
            aggregator.add(entry.map_err(|e| format!("{path}: {e}"))?);
        }
    }
    let report = aggregator.finish(cli.sort, cli.limit);
    let options = RenderOptions {
        lang: cli.lang,
        utc_offset: cli.utc_offset,
    };
    Ok(render(&report, cli.format, &options))
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(&cli) {
        Ok(output) => match io::stdout().lock().write_all(output.as_bytes()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        },
        Err(message) => {
            let label = if cli.lang == Lang::Vi {
                "lỗi"
            } else {
                "error"
            };
            eprintln!("{label}: {message}");
            ExitCode::from(2)
        }
    }
}
