//! The time spent by project, for the invoices: the sessions of the files of the times of a
//! report added up by category, by activity, by both or by task, over all of them or a month,
//! and as a text to paste in a spreadsheet.

use crate::dates::parse_time;
use crate::series::hours_text;
use crate::tab_file::*;
use crate::tasks::field_matches;
use rml_core::prelude::*;
use std::collections::HashMap;

/// The columns of a line of the times: activity, start, end, minutes, category, description,
/// tags.
const ACTIVITY: usize = 0;
const START: usize = 1;
const END: usize = 2;
const MINUTES: usize = 3;
const CATEGORY: usize = 4;
const DESCRIPTION: usize = 5;
const TAG: usize = 6;

/// How the sessions are added up: by one field, by one then the other (a line per group,
/// then a line per part of it), or by task (the three fields).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SummaryGroup {
    Category,
    Activity,
    CategoryActivity,
    ActivityCategory,
    Task,
}

impl SummaryGroup {
    /// From the index of its choice, in the order above.
    pub fn from_index(index: f32) -> Self {
        match index as i32 {
            1 => SummaryGroup::Activity,
            2 => SummaryGroup::CategoryActivity,
            3 => SummaryGroup::ActivityCategory,
            4 => SummaryGroup::Task,
            _ => SummaryGroup::Category,
        }
    }
}

/// What the summary counts.
pub struct SummaryQuery<'a> {
    pub files: &'a [String],
    /// The month ("2026-12"), or "" for all the sessions.
    pub month: &'a str,
    /// Text found in the activity, the category or the tag of a session ("": all).
    pub filter: &'a str,
    pub group: SummaryGroup,
    /// Under each line, the descriptions of its sessions (a line per description).
    pub descriptions: bool,
    /// The name of an empty field, and of an empty description.
    pub none: &'a str,
    pub no_description: &'a str,
    /// The decimal separator of the hours.
    pub decimal: char,
}

/// A line of the summary: a group (level 0), a part of it (level 1, by two fields), a
/// description of its sessions (the last level, with the descriptions).
#[derive(Clone, Debug, PartialEq)]
pub struct SummaryLine {
    pub level: u8,
    pub name: String,
    pub sessions: u32,
    pub minutes: f64,
    /// Lines under it.
    pub has_lines: bool,
    /// A description of sessions.
    pub description: bool,
}

/// The lines of a summary, the largest groups first and each one's lines under it, and their
/// total; roles `level`, `name`, `has_lines` and `description` (bool), `sessions`, `time` (h
/// min), `minutes`, `hours` (decimal) and `share` (of the total).
pub struct TimeSummary {
    pub lines: Vec<SummaryLine>,
    pub sessions: u32,
    pub minutes: f64,
    /// The first and the last day of the sessions counted ("" for none).
    pub first: String,
    pub last: String,
    decimal: char,
    /// The levels of the lines: 1 to 3.
    levels: u8,
}

/// The months of the sessions of `files` ("2026-12"), the most recent first.
pub fn months_of(files: &[String]) -> Vec<String> {
    let mut months: Vec<String> = sessions(files).map(|(day, _)| day[..7].to_string()).collect();
    months.sort_unstable_by(|a, b| b.cmp(a));
    months.dedup();
    months
}

/// "2026-12" as "12/2026".
pub fn month_label(month: &str) -> String {
    match month.split_once('-') {
        Some((year, month)) => format!("{month}/{year}"),
        None => month.to_string(),
    }
}

/// "2026-12-01" as "01/12/2026".
pub fn day_label(day: &str) -> String {
    let parts: Vec<&str> = day.split('-').collect();
    match parts[..] {
        [year, month, day] => format!("{day}/{month}/{year}"),
        _ => day.to_string(),
    }
}

/// The sessions of `files`: their day ("2026-12-01": the start, else the end) and their line,
/// those with minutes and a day only (not a title line).
fn sessions(files: &[String]) -> impl Iterator<Item = (String, Vec<String>)> {
    let lines: Vec<Vec<String>> = files.iter().flat_map(|file| read_rows(file)).collect();
    lines.into_iter().filter_map(|line| {
        let field = |column: usize| line.get(column).map_or("", |f| f.trim());
        field(MINUTES).parse::<f64>().ok().filter(|m| m.is_finite() && *m > 0.0)?;
        let time = parse_time(field(START)).or_else(|| parse_time(field(END)))?;
        Some((time.format("%Y-%m-%d").to_string(), line))
    })
}

/// Hours with two decimals, `decimal` between: "12,50".
pub fn decimal_hours(minutes: f64, decimal: char) -> String {
    format!("{:.2}", minutes / 60.0).replace('.', &decimal.to_string())
}

/// Days of `hours_per_day` with two decimals: "1,25".
pub fn days_text(minutes: f64, hours_per_day: f64, decimal: char) -> String {
    decimal_hours(minutes / hours_per_day, decimal)
}

/// The hours of a day typed: "7", "7,5" or "7.5", up to 24; `None` for anything else.
pub fn day_hours(text: &str) -> Option<f32> {
    text.trim().replace(',', ".").parse::<f32>().ok().filter(|hours| *hours > 0.0 && *hours <= 24.0)
}

/// The sessions of a line of the summary, and the lines under it by name.
#[derive(Default)]
struct Sum {
    sessions: u32,
    minutes: f64,
    under: HashMap<String, Sum>,
}

impl Sum {
    /// A session of `minutes`, counted here and along `path` (the names of the lines under).
    fn add(&mut self, path: &[String], minutes: f64) {
        self.sessions += 1;
        self.minutes += minutes;
        if let Some((name, rest)) = path.split_first() {
            self.under.entry(name.clone()).or_default().add(rest, minutes);
        }
    }

    /// The lines under this one, the largest first, then by name, each followed by its own;
    /// those of the last level `descriptions` are descriptions.
    fn lines(self, level: u8, last: u8, descriptions: bool, lines: &mut Vec<SummaryLine>) {
        let mut under: Vec<(String, Sum)> = self.under.into_iter().collect();
        under.sort_by(|a, b| b.1.minutes.total_cmp(&a.1.minutes).then_with(|| a.0.cmp(&b.0)));
        for (name, sum) in under {
            lines.push(SummaryLine {
                level,
                name,
                sessions: sum.sessions,
                minutes: sum.minutes,
                has_lines: !sum.under.is_empty(),
                description: descriptions && level == last,
            });
            sum.lines(level + 1, last, descriptions, lines);
        }
    }
}

impl TimeSummary {
    pub fn load(query: &SummaryQuery) -> Self {
        let mut all = Sum::default();
        let (mut first, mut last) = (String::new(), String::new());
        for (day, line) in sessions(query.files) {
            if !query.month.is_empty() && !day.starts_with(query.month) {
                continue;
            }
            let field = |column: usize| line.get(column).map_or("", |f| f.trim());
            let (activity, category, tag) = (field(ACTIVITY), field(CATEGORY), field(TAG));
            if !query.filter.trim().is_empty()
                && ![activity, category, tag].iter().any(|f| field_matches(f, query.filter.trim()))
            {
                continue;
            }
            let m: f64 = field(MINUTES).parse().unwrap_or(0.0);
            let name = |text: &str| if text.is_empty() { query.none.to_string() } else { text.to_string() };
            let mut path = match query.group {
                SummaryGroup::Category => vec![name(category)],
                SummaryGroup::Activity => vec![name(activity)],
                SummaryGroup::CategoryActivity => vec![name(category), name(activity)],
                SummaryGroup::ActivityCategory => vec![name(activity), name(category)],
                SummaryGroup::Task => {
                    let fields: Vec<&str> = [activity, category, tag].into_iter().filter(|f| !f.is_empty()).collect();
                    vec![if fields.is_empty() { query.none.to_string() } else { fields.join(" · ") }]
                }
            };
            if query.descriptions {
                let description = field(DESCRIPTION);
                path.push(if description.is_empty() { query.no_description.to_string() } else { description.to_string() });
            }
            all.add(&path, m);
            if first.is_empty() || day < first {
                first = day.clone();
            }
            if day > last {
                last = day;
            }
        }
        let levels = match query.group {
            SummaryGroup::CategoryActivity | SummaryGroup::ActivityCategory => 2,
            _ => 1,
        } + query.descriptions as u8;
        let (sessions, minutes) = (all.sessions, all.minutes);
        let mut lines = Vec::new();
        all.lines(0, levels - 1, query.descriptions, &mut lines);
        TimeSummary { lines, sessions, minutes, first, last, decimal: query.decimal, levels }
    }

    /// The names of the groups of line `row`: that of level 0, then its part (not a
    /// description).
    pub fn path(&self, row: usize) -> Vec<String> {
        let mut path: Vec<String> = Vec::new();
        for line in self.lines.iter().take(row + 1).filter(|line| !line.description) {
            path.truncate(line.level as usize);
            path.push(line.name.clone());
        }
        path
    }

    /// The descriptions under the group `path` and its parts, each once, but `none` (the name
    /// of an empty one); for a summary loaded with its descriptions.
    pub fn descriptions(&self, path: &[String], none: &str) -> Vec<String> {
        let mut group: Vec<&str> = Vec::new();
        let mut found: Vec<String> = Vec::new();
        for line in &self.lines {
            if !line.description {
                group.truncate(line.level as usize);
                group.push(&line.name);
            } else if group.len() >= path.len()
                && group.iter().zip(path).all(|(a, b)| a == b)
                && line.name != none
                && !found.contains(&line.name)
            {
                found.push(line.name.clone());
            }
        }
        found
    }

    /// The share of `minutes` in the total, "35 %".
    fn share(&self, minutes: f64) -> String {
        if self.minutes > 0.0 { format!("{:.0} %", minutes * 100.0 / self.minutes) } else { String::new() }
    }

    /// The summary as lines of fields separated by tabs, for a spreadsheet: `heading`, the
    /// titles (`names`, one per level, then `numbers`: sessions, time, hours, days of
    /// `hours_per_day`, share), the
    /// lines (the name in the column of its level), then `total`. Without `names`, or a
    /// number without a title: those columns are left out.
    pub fn text(&self, heading: &str, names: &[&str], numbers: [Option<&str>; 5], total: &str, hours_per_day: f64) -> String {
        let levels = if names.is_empty() { 0 } else { self.levels as usize };
        let row = |level: usize, name: &str, sessions: u32, minutes: f64| {
            let mut fields = vec![""; levels];
            if levels > 0 {
                fields[level.min(levels - 1)] = name;
            }
            let values = [
                sessions.to_string(),
                hours_text(minutes),
                decimal_hours(minutes, self.decimal),
                days_text(minutes, hours_per_day, self.decimal),
                self.share(minutes),
            ];
            let values = values.into_iter().zip(numbers).filter(|(_, title)| title.is_some()).map(|(value, _)| value);
            fields.iter().map(|f| f.to_string()).chain(values).collect::<Vec<_>>().join("\t") + "\n"
        };
        let mut titles: Vec<&str> = names.iter().copied().chain(std::iter::repeat("")).take(levels).collect();
        titles.extend(numbers.iter().flatten());
        let mut text = format!("{heading}\n{}\n", titles.join("\t"));
        for line in &self.lines {
            text += &row(line.level as usize, &line.name, line.sessions, line.minutes);
        }
        text + &row(0, total, self.sessions, self.minutes)
    }
}

impl RmlTableModel for TimeSummary {
    fn row_count(&self) -> usize {
        self.lines.len()
    }

    fn col_count(&self) -> usize {
        1
    }

    fn data(&self, row: usize, _column: usize, role: &str) -> AbstractValue {
        let line = &self.lines[row];
        match role {
            "level" => AbstractValue::Number(line.level as f32),
            "has_lines" => AbstractValue::Bool(line.has_lines),
            "description" => AbstractValue::Bool(line.description),
            "name" => AbstractValue::String(line.name.clone()),
            "sessions" => AbstractValue::String(line.sessions.to_string()),
            "time" => AbstractValue::String(hours_text(line.minutes)),
            "hours" => AbstractValue::String(decimal_hours(line.minutes, self.decimal)),
            "minutes" => AbstractValue::Number(line.minutes as f32),
            "share" => AbstractValue::String(self.share(line.minutes)),
            _ => AbstractValue::Null,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_up_the_sessions_by_category_then_activity_for_a_month() {
        let dir = std::env::temp_dir().join(format!("timetracker_summary_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("temps.csv").to_str().unwrap().to_string();
        std::fs::write(
            &file,
            "Activité\tDébut\tFin\tMinutes\tCatégorie\tDescription\tÉtiquettes\n\
             Dev\t2026-11-30 10:00:00\t\t60\tClient\t\tfacturable\n\
             Dev\t2026-12-01 10:00:00\t\t90\tClient\tMode hors ligne\tfacturable\n\
             Tests\t2026-12-02 10:00:00\t\t30\tClient\t\tfacturable\n\
             Réunion\t2026-12-03 10:00:00\t\t45\tInterne\t\t\n\
             Dev\t2026-12-04 10:00:00\t\t60\t\t\t\n",
        )
        .unwrap();
        let files = [file];
        assert_eq!(months_of(&files), ["2026-12", "2026-11"]);
        let query = |month, filter, group| SummaryQuery {
            files: &files, month, filter, group, descriptions: false, none: "(aucune)", no_description: "(sans)", decimal: ',',
        };
        let summary = TimeSummary::load(&query("2026-12", "", SummaryGroup::CategoryActivity));
        let lines: Vec<(u8, &str, u32, f64)> =
            summary.lines.iter().map(|l| (l.level, l.name.as_str(), l.sessions, l.minutes)).collect();
        assert_eq!(
            lines,
            [
                (0, "Client", 2, 120.0),
                (1, "Dev", 1, 90.0),
                (1, "Tests", 1, 30.0),
                (0, "(aucune)", 1, 60.0),
                (1, "Dev", 1, 60.0),
                (0, "Interne", 1, 45.0),
                (1, "Réunion", 1, 45.0),
            ]
        );
        assert_eq!((summary.sessions, summary.minutes), (4, 225.0));
        assert_eq!((summary.first.as_str(), summary.last.as_str()), ("2026-12-01", "2026-12-04"));
        assert_eq!(summary.data(0, 0, "hours").to_string(), "2,00");
        assert_eq!(summary.data(0, 0, "share").to_string(), "53 %");

        // Billable only, all the months, by task.
        let summary = TimeSummary::load(&query("", "FACTUR", SummaryGroup::Task));
        let lines: Vec<(&str, f64)> = summary.lines.iter().map(|l| (l.name.as_str(), l.minutes)).collect();
        assert_eq!(lines, [("Dev · Client · facturable", 150.0), ("Tests · Client · facturable", 30.0)]);
        assert_eq!(
            summary.text("Verger", &["Tâche"], [Some("Sessions"), Some("Temps"), Some("Heures"), None, None], "Total", 7.0),
            "Verger\nTâche\tSessions\tTemps\tHeures\n\
             Dev · Client · facturable\t2\t2 h 30\t2,50\n\
             Tests · Client · facturable\t1\t30 min\t0,50\n\
             Total\t3\t3 h 00\t3,00\n"
        );

        // With the descriptions, under each line, in a column of their own.
        let summary = TimeSummary::load(&SummaryQuery { descriptions: true, ..query("2026-12", "client", SummaryGroup::Category) });
        let lines: Vec<(u8, &str, bool, bool)> =
            summary.lines.iter().map(|l| (l.level, l.name.as_str(), l.has_lines, l.description)).collect();
        assert_eq!(lines, [(0, "Client", true, false), (1, "Mode hors ligne", false, true), (1, "(sans)", false, true)]);
        assert_eq!(
            summary.text("V", &["Catégorie", "Description"], [Some("S"), Some("T"), Some("H"), None, None], "Total", 7.0),
            "V\nCatégorie\tDescription\tS\tT\tH\n\
             Client\t\t2\t2 h 00\t2,00\n\
             \tMode hors ligne\t1\t1 h 30\t1,50\n\
             \t(sans)\t1\t30 min\t0,50\n\
             Total\t\t2\t2 h 00\t2,00\n"
        );

        // Only the columns with a title.
        assert_eq!(
            summary.text("V", &["Catégorie", "Description"], [None, None, Some("H"), Some("J"), Some("P")], "Total", 7.0),
            "V\nCatégorie\tDescription\tH\tJ\tP\n\
             Client\t\t2,00\t0,29\t100 %\n\
             \tMode hors ligne\t1,50\t0,21\t75 %\n\
             \t(sans)\t0,50\t0,07\t25 %\n\
             Total\t\t2,00\t0,29\t100 %\n"
        );
        assert_eq!(summary.text("V", &[], [None, None, Some("H"), None, None], "Total", 7.0), "V\nH\n2,00\n1,50\n0,50\n2,00\n");

        // The descriptions of a line alone: those of a group, of a part of it, none.
        let summary = TimeSummary::load(&SummaryQuery { descriptions: true, ..query("", "", SummaryGroup::CategoryActivity) });
        let row = |name: &str| summary.lines.iter().position(|l| l.name == name).unwrap();
        assert_eq!(summary.path(row("Client")), ["Client"]);
        assert_eq!(summary.path(row("Tests")), ["Client", "Tests"]);
        assert_eq!(summary.descriptions(&summary.path(row("Client")), "(sans)"), ["Mode hors ligne"]);
        assert_eq!(summary.descriptions(&summary.path(row("Dev")), "(sans)"), ["Mode hors ligne"]);
        assert!(summary.descriptions(&summary.path(row("Tests")), "(sans)").is_empty());

        assert_eq!([day_hours("7,5"), day_hours(" 8 "), day_hours("0"), day_hours(""), day_hours("x")], [Some(7.5), Some(8.0), None, None, None]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_report_without_sessions_has_an_empty_summary() {
        let files = ["/nowhere/temps.csv".to_string()];
        assert!(months_of(&files).is_empty());
        let summary = TimeSummary::load(&SummaryQuery {
            files: &files, month: "", filter: "", group: SummaryGroup::Task, descriptions: true, none: "", no_description: "", decimal: '.',
        });
        assert_eq!((summary.row_count(), summary.sessions, summary.minutes), (0, 0, 0.0));
        assert_eq!(summary.text("V", &["T"], [Some("S"), None, None, None, Some("P")], "Total", 7.0), "V\nT\t\tS\tP\nTotal\t\t0\t\n");
        assert_eq!((month_label("2026-12"), day_label("2026-12-01")), ("12/2026".to_string(), "01/12/2026".to_string()));
        assert_eq!((days_text(450.0, 7.5, '.'), day_hours("24"), day_hours("24,5")), ("1.00".to_string(), Some(24.0), None));
    }
}
