//! The times of a report as a chart: the hours of each day, week or month, by category, by
//! activity, or in all (the model of a `Graph`, see `rml_core::chart`).

use crate::tab_file::*;
use crate::dates::parse_time;
use chrono::{Datelike, Duration, NaiveDate};
use rml_core::prelude::*;
use std::collections::HashMap;

/// The columns of a line of the times: activity, start, end, minutes, category.
const ACTIVITY: usize = 0;
const START: usize = 1;
const END: usize = 2;
const MINUTES: usize = 3;
const CATEGORY: usize = 4;

/// The most series: the groups after them are added up in a last one, « Autres ».
const MAX_SERIES: usize = 8;

/// What a point of the X axis is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Period {
    Day,
    Week,
    Month,
}

impl Period {
    /// From the index of its choice: day, week, month.
    pub fn from_index(index: f32) -> Self {
        match index as i32 {
            0 => Period::Day,
            1 => Period::Week,
            _ => Period::Month,
        }
    }

    /// The first day of the period of `date`: itself, its Monday, the 1st of its month.
    fn start(self, date: NaiveDate) -> NaiveDate {
        match self {
            Period::Day => date,
            Period::Week => date - Duration::days(date.weekday().num_days_from_monday() as i64),
            Period::Month => date.with_day(1).unwrap_or(date),
        }
    }

    /// The first day of the period after the one starting at `start`.
    fn next(self, start: NaiveDate) -> NaiveDate {
        match self {
            Period::Day => start + Duration::days(1),
            Period::Week => start + Duration::days(7),
            Period::Month => start.checked_add_months(chrono::Months::new(1)).unwrap_or(start),
        }
    }

    /// The label of the period starting at `start`; `week` is the letter before the number
    /// of a week (S, W).
    fn label(self, start: NaiveDate, week: &str) -> String {
        match self {
            Period::Day => start.format("%d/%m/%y").to_string(),
            Period::Week => format!("{week}{:02} {}", start.iso_week().week(), start.format("%y")),
            Period::Month => start.format("%m/%Y").to_string(),
        }
    }
}

/// What the series are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Group {
    Category,
    Activity,
    /// One series, the total.
    Total,
}

impl Group {
    /// From the index of its choice: category, activity, total.
    pub fn from_index(index: f32) -> Self {
        match index as i32 {
            0 => Group::Category,
            1 => Group::Activity,
            _ => Group::Total,
        }
    }
}

/// The texts of the chart, in the language of the application.
pub struct SeriesTexts {
    /// The series of a line without a category (or an activity).
    pub none: String,
    /// The series after the [`MAX_SERIES`] - 1 first ones.
    pub others: String,
    /// The one series of [`Group::Total`].
    pub total: String,
    /// The letter before the number of a week.
    pub week: String,
}

/// The hours of each period (a row), by group (a column after the label): from the first
/// period with a time to the last, those without any at 0.
pub struct TimesSeries {
    labels: Vec<String>,
    series: Vec<String>,
    /// Minutes, `[row][series]`.
    minutes: Vec<Vec<f64>>,
}

impl TimesSeries {
    /// The lines of the files `files` (of the times), with the minutes of each.
    pub fn load(files: &[String], period: Period, group: Group, texts: &SeriesTexts) -> Self {
        let mut lines = Vec::new();
        for file in files {
            lines.extend(read_rows(file));
        }
        Self::from_lines(&lines, period, group, texts)
    }

    /// A line counts with a date (its start, else its end) and minutes; a title line has
    /// none.
    pub fn from_lines(lines: &Rows, period: Period, group: Group, texts: &SeriesTexts) -> Self {
        let field = |line: &Vec<String>, column: usize| line.get(column).map(|f| f.trim().to_string()).unwrap_or_default();
        // (period, group, minutes)
        let mut times: Vec<(NaiveDate, String, f64)> = Vec::new();
        for line in lines {
            let date = parse_time(&field(line, START)).or_else(|| parse_time(&field(line, END)));
            let minutes = field(line, MINUTES).parse::<f64>().ok().filter(|m| m.is_finite() && *m > 0.0);
            let (Some(date), Some(minutes)) = (date, minutes) else { continue };
            let name = match group {
                Group::Category => field(line, CATEGORY),
                Group::Activity => field(line, ACTIVITY),
                Group::Total => texts.total.clone(),
            };
            let name = if name.is_empty() { texts.none.clone() } else { name };
            times.push((period.start(date.date()), name, minutes));
        }

        // The groups, the largest first; past the most, « Autres ».
        let mut totals: HashMap<&str, f64> = HashMap::new();
        for (_, name, minutes) in &times {
            *totals.entry(name).or_default() += minutes;
        }
        let mut groups: Vec<(&str, f64)> = totals.into_iter().collect();
        groups.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
        let kept = if groups.len() > MAX_SERIES { MAX_SERIES - 1 } else { groups.len() };
        let mut series: Vec<String> = groups[..kept].iter().map(|(name, _)| name.to_string()).collect();
        if groups.len() > kept {
            series.push(texts.others.clone());
        }
        let column = |name: &str| series.iter().position(|s| s == name).unwrap_or(series.len() - 1);

        let (Some(first), Some(last)) = (times.iter().map(|t| t.0).min(), times.iter().map(|t| t.0).max()) else {
            return TimesSeries { labels: Vec::new(), series, minutes: Vec::new() };
        };
        let mut starts = vec![first];
        while let Some(&start) = starts.last().filter(|&&start| start < last) {
            starts.push(period.next(start));
        }
        let row_of: HashMap<NaiveDate, usize> = starts.iter().enumerate().map(|(row, &start)| (start, row)).collect();
        let mut minutes = vec![vec![0.0; series.len()]; starts.len()];
        for (start, name, m) in &times {
            minutes[row_of[start]][column(name)] += m;
        }
        let labels = starts.iter().map(|&start| period.label(start, &texts.week)).collect();
        TimesSeries { labels, series, minutes }
    }
}

/// `minutes` as "2 h 05", or "45 min" under an hour.
pub fn hours_text(minutes: f64) -> String {
    let minutes = minutes.round() as i64;
    if minutes < 60 {
        format!("{minutes} min")
    } else {
        format!("{} h {:02}", minutes / 60, minutes % 60)
    }
}

impl RmlTableModel for TimesSeries {
    fn row_count(&self) -> usize {
        self.labels.len()
    }

    fn col_count(&self) -> usize {
        1 + self.series.len()
    }

    /// Column 0: the label of the period; the others: the hours (`value`) and their text
    /// (`display`).
    fn data(&self, row: usize, col: usize, role: &str) -> AbstractValue {
        match (col, role) {
            (0, "value") => AbstractValue::String(self.labels[row].clone()),
            (0, _) => AbstractValue::Null,
            (col, "value") => AbstractValue::Number((self.minutes[row][col - 1] / 60.0) as f32),
            (col, "display") => AbstractValue::String(hours_text(self.minutes[row][col - 1])),
            _ => AbstractValue::Null,
        }
    }

    fn header_data(&self, section: usize, horizontal: bool, _role: &str) -> AbstractValue {
        match (horizontal, section) {
            (true, 1..) if section <= self.series.len() => AbstractValue::String(self.series[section - 1].clone()),
            _ => AbstractValue::Null,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts() -> SeriesTexts {
        SeriesTexts { none: "(aucune)".into(), others: "Autres".into(), total: "Total".into(), week: "S".into() }
    }

    fn line(activity: &str, start: &str, end: &str, minutes: &str, category: &str) -> Vec<String> {
        [activity, start, end, minutes, category].map(String::from).to_vec()
    }

    fn lines() -> Rows {
        vec![
            line("Activité", "Début", "Fin", "Minutes", "Catégorie"),
            line("dev", "2026-12-01 09:00:00", "2026-12-01 10:00:00", "60", "Projet"),
            line("revue", "2026-12-01 14:00", "", "30", ""),
            line("dev", "", "2026-12-03 10:00:00", "90", "Projet"),
            line("dev", "midi", "", "45", "Projet"),
            line("mail", "2026-12-08 08:00:00", "", "15", "Admin"),
        ]
    }

    #[test]
    fn the_hours_of_each_day_by_category() {
        let series = TimesSeries::from_lines(&lines(), Period::Day, Group::Category, &texts());
        assert_eq!(series.series, ["Projet", "(aucune)", "Admin"]);
        // From the 1st to the 8th, the days without a time at 0.
        assert_eq!(series.row_count(), 8);
        assert_eq!(series.data(0, 0, "value"), AbstractValue::String("01/12/26".into()));
        assert_eq!(series.data(0, 1, "value"), AbstractValue::Number(1.0));
        assert_eq!(series.data(0, 2, "display"), AbstractValue::String("30 min".into()));
        assert_eq!(series.data(1, 1, "value"), AbstractValue::Number(0.0));
        assert_eq!(series.data(2, 1, "display"), AbstractValue::String("1 h 30".into()));
        assert_eq!(series.header_data(3, true, "display"), AbstractValue::String("Admin".into()));
        assert_eq!(series.header_data(4, true, "display"), AbstractValue::Null);
    }

    #[test]
    fn weeks_months_activities_and_the_total() {
        let series = TimesSeries::from_lines(&lines(), Period::Week, Group::Activity, &texts());
        assert_eq!(series.series, ["dev", "revue", "mail"]);
        assert_eq!(series.labels, ["S49 26", "S50 26"]);
        assert_eq!(series.data(0, 1, "value"), AbstractValue::Number(2.5));
        let series = TimesSeries::from_lines(&lines(), Period::Month, Group::Total, &texts());
        assert_eq!(series.series, ["Total"]);
        assert_eq!(series.labels, ["12/2026"]);
        assert_eq!(series.data(0, 1, "display"), AbstractValue::String("3 h 15".into()));
        let empty = TimesSeries::from_lines(&Vec::new(), Period::Month, Group::Total, &texts());
        assert_eq!((empty.row_count(), empty.col_count()), (0, 1));
    }

    #[test]
    fn past_the_most_series_the_others_are_added_up() {
        let lines: Rows = (0..10)
            .map(|i| line("a", "2026-12-01 09:00", "", &(100 - i).to_string(), &format!("c{i}")))
            .collect();
        let series = TimesSeries::from_lines(&lines, Period::Month, Group::Category, &texts());
        assert_eq!(series.series.len(), MAX_SERIES);
        assert_eq!(series.series[MAX_SERIES - 1], "Autres");
        // c7, c8, c9: 93 + 92 + 91.
        assert_eq!(series.minutes[0][MAX_SERIES - 1], 276.0);
    }
}
