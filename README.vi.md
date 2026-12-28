> [English](README.md) | **Tiếng Việt**

# mariadb-slowlog-vi

[![CI](https://github.com/thanhan92f1/mariadb-slowlog-vi/actions/workflows/ci.yml/badge.svg)](https://github.com/thanhan92f1/mariadb-slowlog-vi/actions/workflows/ci.yml)

> Dự án cá nhân độc lập. Không phải sản phẩm chính thức của, và không được
> MariaDB Foundation hay MariaDB plc bảo trợ. MariaDB là nhãn hiệu của MariaDB plc / MariaDB Foundation.

Công cụ dòng lệnh (một file chạy duy nhất) để **tổng hợp slow query log của
MariaDB và MySQL**. Các câu lệnh được gom theo *mẫu truy vấn* (fingerprint: giá
trị cụ thể thay bằng `?`, danh sách `IN (...)` và `VALUES` nhiều dòng được thu
gọn), rồi xếp hạng theo tổng thời gian, thời gian trung bình, p95, lớn nhất, số
lần chạy, số dòng quét hoặc tỉ lệ dòng quét / dòng trả về. Kết quả xuất ra bảng
trên terminal, JSON hoặc Markdown, nhãn tiếng Việt (mặc định) hoặc tiếng Anh.

* Hiểu các trường riêng của MariaDB: `Thread_id`, `Schema`, `QC_hit`,
  `Rows_affected`, `Bytes_sent`, `Full_scan`, `Filesort`,
  `Tmp_table_on_disk`… và các dòng `# explain:` khi bật
  `log_slow_verbosity=explain`.
* Đọc được cả định dạng MySQL 5.7 / 8.x (`# Time: 2026-12-28T03:20:01Z`,
  `Id:` trong `User@Host`, `use db;`).
* Đọc kiểu luồng (streaming): bộ nhớ chỉ tăng theo số mẫu truy vấn khác nhau,
  không theo dung lượng log, nên xử lý được file hàng chục GB. Tự nhận file gzip
  (`slow.log.1.gz`); `-` là đọc từ stdin.
* Bộ lọc: khoảng thời gian, cơ sở dữ liệu, người dùng, thời gian tối thiểu.

## Cài đặt

Tải bản dựng sẵn cho Linux (musl tĩnh), macOS hoặc Windows ở
[trang releases](https://github.com/thanhan92f1/mariadb-slowlog-vi/releases)
và kiểm tra với `SHA256SUMS`, hoặc tự build bằng Rust 1.82+:

```sh
cargo install --git https://github.com/thanhan92f1/mariadb-slowlog-vi --tag v0.1.0
```

## Bắt đầu nhanh

Bật slow query log (MariaDB 10.11 / 11.4):

```sql
SET GLOBAL slow_query_log_file = '/var/log/mysql/slow.log';
SET GLOBAL long_query_time = 0.5;            -- giây
SET GLOBAL log_slow_verbosity = 'query_plan,explain';
SET GLOBAL slow_query_log = 1;
```

Rồi tổng hợp (máy chủ đặt giờ Việt Nam, UTC+7):

```console
$ mariadb-slowlog-vi /var/log/mysql/slow.log --utc-offset +07:00 -n 3
Số truy vấn đọc được: 10
Khớp bộ lọc: 10  |  Mẫu truy vấn: 7  |  Tổng thời gian: 11.320s
Khoảng thời gian: 2026-12-28 10:15:30 → 2026-12-28 11:40:00 (UTC+07:00)

#  ID                Số lần  Tổng (s)  TB (s)  P95 (s)  Max (s)  Dòng quét  Quét/trả  CSDL  Mẫu truy vấn
-  ----------------  ------  --------  ------  -------  -------  ---------  --------  ----  ------------
1  …                      3     4.300   1.433    2.100    2.100     750000  375000.0  shop  select * from orders where customer_email = ?
…
```

Có thể thử ngay với các log mẫu trong `tests/fixtures/`.

### Ví dụ thường dùng

```sh
# 20 mẫu truy vấn chậm nhất theo p95 của CSDL "shop" trong giờ cao điểm hôm qua
mariadb-slowlog-vi slow.log --db shop --sort p95 -n 20 \
  --utc-offset +07:00 --since "2026-12-28 19:00" --until "2026-12-28 22:00"

# Truy vấn quét nhiều dòng nhưng trả về ít (thường do thiếu chỉ mục)
mariadb-slowlog-vi slow.log --sort ratio

# Gộp nhiều file đã xoay vòng, xuất báo cáo Markdown để dán vào ticket
mariadb-slowlog-vi slow.log slow.log.1.gz slow.log.2.gz --format markdown > bao-cao.md

# Xuất JSON cho script/Grafana, chỉ lấy câu chạy lâu hơn 1 giây của user "app"
zcat slow.log.*.gz | mariadb-slowlog-vi - --user app --min-time 1 --format json -n 0
```

## Cách dùng

```text
mariadb-slowlog-vi [TUỲ CHỌN] [FILE]...

  FILE                     file slow log, thường hoặc .gz; "-" = stdin (mặc định)
  -f, --format <FMT>       table (mặc định) | json | markdown
  -s, --sort <KEY>         total (mặc định) | avg | p95 | max | count | rows-examined | ratio
  -n, --limit <N>          số mẫu truy vấn hiển thị, 0 = tất cả (mặc định 10)
      --since <TIME>       từ thời điểm TIME (tính cả TIME)
      --until <TIME>       trước thời điểm TIME
      --utc-offset <OFF>   múi giờ máy chủ, ví dụ +07:00 (mặc định +00:00)
      --db <NAME>          chỉ CSDL mặc định này (Schema)
      --user <NAME>        chỉ người dùng này
      --min-time <SEC>     bỏ qua câu chạy nhanh hơn SEC giây
      --lang <vi|en>       ngôn ngữ của bảng/Markdown (mặc định vi)
```

`TIME` có dạng `YYYY-MM-DD`, `YYYY-MM-DD HH:MM[:SS]` (hoặc dùng `T`), có thể kèm
`Z` hoặc `±HH:MM`, hoặc `@<giây Unix>`.

### Múi giờ

Mỗi bản ghi của MariaDB có `SET timestamp=<giây Unix>;` và công cụ ưu tiên dùng
giá trị này. Dòng `# Time:` của MariaDB là **giờ địa phương của máy chủ** và
không ghi múi giờ, vì vậy hãy truyền `--utc-offset` (ví dụ `+07:00` cho Việt
Nam) để đọc đúng; cùng độ lệch đó được áp dụng cho `--since`/`--until` và cho
thời gian in ra ở bảng/Markdown. JSON luôn dùng giây Unix.

### Các chỉ số

| trường | ý nghĩa |
|---|---|
| `count` | số lần chạy |
| `total_time`, `avg_time`, `max_time` | giây |
| `p95_time` | phân vị 95, phương pháp nearest-rank |
| `examined_per_sent` | dòng quét / dòng trả về (dòng trả về tính tối thiểu là 1); giá trị cao thường do thiếu chỉ mục hoặc chỉ mục kém chọn lọc |
| `full_scan`, `filesort`, `tmp_table_on_disk`, `qc_hits` | số lần chạy có cờ tương ứng của MariaDB |
| `sample`, `explain` | lần chạy chậm nhất và các dòng `# explain:` của nó |

`id` là mã băm FNV-1a 64 bit ổn định của mẫu truy vấn, dùng để theo dõi một câu
truy vấn qua nhiều ngày, nhiều máy.

## Dùng như thư viện

Crate cung cấp `parser::SlowLogReader` (iterator các bản ghi),
`fingerprint::fingerprint` và `aggregate::Aggregator`; xem ví dụ trong
`src/lib.rs`.

## Phát triển

```sh
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test
```

CI còn chạy container MariaDB 10.11 và 11.4, sinh slow log thật với
`log_slow_verbosity=explain` rồi kiểm tra kết quả tổng hợp.

## Giấy phép

Phát hành theo [Apache License 2.0](LICENSE-APACHE) hoặc [MIT](LICENSE-MIT), tuỳ bạn chọn.
