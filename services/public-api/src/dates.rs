// spec: REQ-API-G0T1
//! UTC calendar dates, as far as a date range needs them.

/// Days since 1970-01-01.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Day(pub i64);

impl Day {
    /// Reads `YYYY-MM-DD` between 1970 and 2100, and nothing else.
    pub fn parse(text: &str) -> Option<Day> {
        let b = text.as_bytes();
        let shaped = b.len() == 10
            && b[4] == b'-'
            && b[7] == b'-'
            && b.iter()
                .enumerate()
                .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
        if !shaped {
            return None;
        }
        let year: i64 = text[0..4].parse().ok()?;
        let month: i64 = text[5..7].parse().ok()?;
        let date: i64 = text[8..10].parse().ok()?;
        if !(1970..=2100).contains(&year) || !(1..=12).contains(&month) || date < 1 {
            return None;
        }
        let day = Day(days_from_civil(year, month, date));
        // 31 April would turn into 1 May; only a date that survives the round trip exists.
        (day.civil() == (year, month, date)).then_some(day)
    }

    pub fn next(self) -> Day {
        Day(self.0 + 1)
    }

    fn civil(self) -> (i64, i64, i64) {
        let z = self.0 + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let date = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        (yoe + era * 400 + i64::from(month <= 2), month, date)
    }
}

fn days_from_civil(year: i64, month: i64, date: i64) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + date - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

impl std::fmt::Display for Day {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (year, month, date) = self.civil();
        write!(f, "{year:04}-{month:02}-{date:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_read_and_written() {
        assert_eq!(Day::parse("1970-01-01"), Some(Day(0)));
        assert_eq!(Day::parse("2026-03-01"), Some(Day(20_513)));
        for text in ["2024-02-29", "2026-12-31", "2100-01-01"] {
            assert_eq!(Day::parse(text).unwrap().to_string(), text);
        }
        assert_eq!(
            Day::parse("2026-12-31").unwrap().next().to_string(),
            "2027-01-01"
        );
    }

    #[test]
    fn anything_else_is_refused() {
        for text in [
            "",
            "2026-3-1",
            "2026-02-29",
            "2026-04-31",
            "2026-13-01",
            "2026-00-10",
            "1969-12-31",
            "2101-01-01",
            "2026-03-01 ",
            "2026-03-01'",
            "+026-03-01",
        ] {
            assert_eq!(Day::parse(text), None, "{text}");
        }
    }
}
