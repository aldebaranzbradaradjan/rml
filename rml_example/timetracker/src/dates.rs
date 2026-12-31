//! The times of the sessions, and the fields of a date in the paths of the files.

use chrono::NaiveDateTime;
use rml_core::local_now;

const TIME_FORMAT: &str = "%Y-%m-%d %H:%M:%S";

/// A date and its time, with or without the seconds.
pub fn parse_time(text: &str) -> Option<NaiveDateTime> {
    let parse = |format| NaiveDateTime::parse_from_str(text.trim(), format).ok();
    parse(TIME_FORMAT).or_else(|| parse("%Y-%m-%d %H:%M"))
}

pub fn time_text(time: NaiveDateTime) -> String {
    time.format(TIME_FORMAT).to_string()
}

pub fn now_text() -> String {
    time_text(local_now())
}

/// 0 if the end comes first, or if one of them is no time.
pub fn seconds_between(start: &str, end: &str) -> i64 {
    match (parse_time(start), parse_time(end)) {
        (Some(start), Some(end)) => (end - start).num_seconds().max(0),
        _ => 0,
    }
}

/// To the nearest one.
pub fn minutes_between(start: &str, end: &str) -> i64 {
    (seconds_between(start, end) + 30) / 60
}

pub fn clock_text(seconds: i64) -> String {
    format!("{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
}

/// The fields of a date a path can hold, and their chrono format.
const DATE_FIELDS: &[(&str, &str)] = &[
    ("{yyyy}", "%Y"),
    ("{yy}", "%y"),
    ("{mm}", "%m"),
    ("{dd}", "%d"),
    ("{hh}", "%H"),
    ("{min}", "%M"),
    ("{ss}", "%S"),
    ("{ww}", "%V"),
];

/// `path` with the fields of a date replaced by those of `now`: `temps_{yyyy}-{mm}.csv`
/// is `temps_2026-12.csv` in December 2026. `{ww}` is the week (ISO 8601), `{min}` the
/// minutes; a field is written between braces, so a name keeps its letters (`comm`, `add`).
fn dated_path(path: &str, now: NaiveDateTime) -> String {
    (DATE_FIELDS.iter()).fold(path.to_string(), |path, (field, format)| {
        path.replace(field, &now.format(format).to_string())
    })
}

/// [`dated_path`] with the fields of this moment.
pub fn dated_now(path: &str) -> String {
    dated_path(path, local_now())
}

/// The width of the digits of each field of a date: `{yyyy}` 4, the others 2.
fn field_width(field: &str) -> usize {
    if field == "{yyyy}" { 4 } else { 2 }
}

/// Whether `name` is a name `part` (a part of a path, between two `/`) can give.
fn matches_dated(part: &str, name: &str) -> bool {
    let mask = (DATE_FIELDS.iter()).fold(part.to_string(), |mask, (field, _)| {
        mask.replace(field, &"\0".repeat(field_width(field)))
    });
    let (mut mask, mut name) = (mask.chars(), name.chars());
    loop {
        match (mask.next(), name.next()) {
            (None, None) => return true,
            (Some('\0'), Some(c)) if c.is_ascii_digit() => {}
            (Some(m), Some(c)) if m == c => {}
            _ => return false,
        }
    }
}

/// The files a path with fields of a date (`{yyyy}/temps_{mm}.csv`) names, the most recent
/// first.
pub fn dated_files(pattern: &str) -> Vec<String> {
    let join = |base: &str, part: &str| match base {
        "" => part.to_string(),
        _ if base.ends_with('/') => format!("{base}{part}"),
        _ => format!("{base}/{part}"),
    };
    let mut paths = vec![if pattern.starts_with('/') { "/" } else { "" }.to_string()];
    for part in pattern.split('/').filter(|part| !part.is_empty()) {
        let dated = DATE_FIELDS.iter().any(|(field, _)| part.contains(field));
        paths = (paths.iter())
            .flat_map(|base| {
                if !dated {
                    return vec![join(base, part)];
                }
                let folder = std::fs::read_dir(if base.is_empty() { "." } else { base });
                (folder.into_iter().flatten().flatten())
                    .filter_map(|entry| entry.file_name().into_string().ok())
                    .filter(|name| matches_dated(part, name))
                    .map(|name| join(base, &name))
                    .collect()
            })
            .collect();
    }
    paths.retain(|path| std::path::Path::new(path).is_file());
    paths.sort_by(|a, b| b.cmp(a));
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_takes_the_date_of_its_fields() {
        let now = chrono::NaiveDate::from_ymd_opt(2026, 3, 4)
            .unwrap()
            .and_hms_opt(5, 6, 7)
            .unwrap();
        assert_eq!(
            dated_path("t_{yyyy}-{mm}-{dd}_{hh}h{min}m{ss}.csv", now),
            "t_2026-03-04_05h06m07.csv"
        );
        assert_eq!(
            dated_path("{yy}/semaine_{ww}.csv", now),
            "26/semaine_10.csv"
        );
        assert_eq!(dated_path("comm_dd_mm.csv", now), "comm_dd_mm.csv");
    }

    #[test]
    fn the_files_of_a_dated_path_are_found_most_recent_first() {
        let dir = std::env::temp_dir().join(format!("timetracker_test_{}", std::process::id()));
        for file in [
            "2025/t_11.csv",
            "2026/t_01.csv",
            "2026/t_12.csv",
            "2026/t_x1.csv",
            "2026/u_01.csv",
            "abcd/t_01.csv",
        ] {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        let root = dir.to_str().unwrap();
        let found = dated_files(&format!("{root}/{{yyyy}}/t_{{mm}}.csv"));
        std::fs::remove_dir_all(&dir).unwrap();
        let names: Vec<_> = found
            .iter()
            .map(|path| path.strip_prefix(root).unwrap())
            .collect();
        assert_eq!(
            names,
            ["/2026/t_12.csv", "/2026/t_01.csv", "/2025/t_11.csv"]
        );
    }

    #[test]
    fn times_are_read_and_the_time_between_them_is_never_negative() {
        assert_eq!(parse_time(" 2026-12-01 14:00 "), parse_time("2026-12-01 14:00:00"));
        for text in ["", "midi", "2026-13-01 10:00:00", "2026-12-01"] {
            assert_eq!(parse_time(text), None, "{text:?}");
        }
        let between = |start, end| (seconds_between(start, end), minutes_between(start, end));
        // To the nearest minute; past midnight.
        assert_eq!(between("2026-12-01 10:00:00", "2026-12-01 10:01:29"), (89, 1));
        assert_eq!(between("2026-12-01 10:00:00", "2026-12-01 10:01:30"), (90, 2));
        assert_eq!(between("2026-12-31 23:50:00", "2027-01-01 00:10:00"), (1200, 20));
        assert_eq!(between("2026-12-01 10:00:00", "2026-12-01 09:00:00"), (0, 0));
        assert_eq!(between("2026-12-01 10:00:00", ""), (0, 0));
        assert_eq!(clock_text(0), "00:00:00");
        assert_eq!(clock_text(100 * 3600 + 62), "100:01:02");
    }
}
