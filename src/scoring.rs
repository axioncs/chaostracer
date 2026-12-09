// Sparse scores: missing days count as 0 unless skip_empty.
use crate::model::DayScore;
use chrono::{Datelike, Duration, NaiveDate, Weekday};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CategoryUsage {
    pub hours: f64,
    pub weight: f64,
    pub cap_h: Option<f64>,
}

pub fn contribution(u: &CategoryUsage) -> f64 {
    let hours = u.hours.max(0.0);
    let capped = match u.cap_h {
        Some(cap) => hours.min(cap.max(0.0)),
        None => hours,
    };
    capped * u.weight.max(0.0)
}

pub fn day_score(usages: &[CategoryUsage], daily_target: f64) -> f64 {
    if daily_target <= 0.0 {
        return 0.0;
    }
    let total: f64 = usages.iter().map(contribution).sum();
    (total / daily_target * 100.0).clamp(0.0, 100.0)
}

fn by_date(scores: &[DayScore]) -> HashMap<NaiveDate, f64> {
    scores.iter().map(|d| (d.date, d.score)).collect()
}

fn first_date(scores: &[DayScore]) -> Option<NaiveDate> {
    scores.iter().map(|d| d.date).min()
}

fn mean_over(
    map: &HashMap<NaiveDate, f64>,
    from: NaiveDate,
    to: NaiveDate,
    skip_empty: bool,
) -> f64 {
    let (mut sum, mut count) = (0.0, 0u32);
    let mut d = from;
    while d <= to {
        match map.get(&d) {
            Some(s) => {
                sum += s;
                count += 1;
            }
            None if !skip_empty => count += 1,
            None => {}
        }
        d += Duration::days(1);
    }
    if count == 0 {
        0.0
    } else {
        sum / f64::from(count)
    }
}

pub fn rolling_avg(scores: &[DayScore], end: NaiveDate, n: u32, skip_empty: bool) -> f64 {
    if n == 0 {
        return 0.0;
    }
    let from = end - Duration::days(i64::from(n) - 1);
    mean_over(&by_date(scores), from, end, skip_empty)
}

pub fn all_time_avg(scores: &[DayScore], today: NaiveDate, skip_empty: bool) -> f64 {
    match first_date(scores) {
        Some(first) if first <= today => mean_over(&by_date(scores), first, today, skip_empty),
        _ => 0.0,
    }
}

pub fn ema(scores: &[DayScore], today: NaiveDate, alpha: f64, skip_empty: bool) -> f64 {
    let alpha = alpha.clamp(0.0, 1.0);
    let map = by_date(scores);
    let Some(first) = first_date(scores) else {
        return 0.0;
    };
    let mut value: Option<f64> = None;
    let mut d = first;
    while d <= today {
        let sample = match map.get(&d) {
            Some(s) => Some(*s),
            None if skip_empty => None,
            None => Some(0.0),
        };
        if let Some(s) = sample {
            value = Some(match value {
                None => s,
                Some(prev) => alpha * s + (1.0 - alpha) * prev,
            });
        }
        d += Duration::days(1);
    }
    value.unwrap_or(0.0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Streak {
    pub current: u32,
    pub best: u32,
}

pub fn streak(scores: &[DayScore], today: NaiveDate, threshold: f64) -> Streak {
    let map = by_date(scores);
    let ok = |d: NaiveDate| map.get(&d).is_some_and(|s| *s >= threshold);

    let mut cursor = if ok(today) {
        today
    } else {
        today - Duration::days(1)
    };
    let mut current = 0;
    while ok(cursor) {
        current += 1;
        cursor -= Duration::days(1);
    }

    let mut days: Vec<NaiveDate> = scores
        .iter()
        .filter(|d| d.score >= threshold)
        .map(|d| d.date)
        .collect();
    days.sort_unstable();
    days.dedup();
    let (mut best, mut run, mut prev): (u32, u32, Option<NaiveDate>) = (0, 0, None);
    for d in days {
        run = match prev {
            Some(p) if d - p == Duration::days(1) => run + 1,
            _ => 1,
        };
        best = best.max(run);
        prev = Some(d);
    }
    Streak {
        current,
        best: best.max(current),
    }
}

fn days_in_range(
    scores: &[DayScore],
    from: NaiveDate,
    to: NaiveDate,
    skip_empty: bool,
) -> Vec<DayScore> {
    if from > to {
        return Vec::new();
    }
    let map = by_date(scores);
    let mut out = Vec::new();
    let mut d = from;
    while d <= to {
        match map.get(&d) {
            Some(s) => out.push(DayScore { date: d, score: *s }),
            None if !skip_empty => out.push(DayScore {
                date: d,
                score: 0.0,
            }),
            None => {}
        }
        d += Duration::days(1);
    }
    out
}

pub fn best_day(
    scores: &[DayScore],
    from: NaiveDate,
    to: NaiveDate,
    skip_empty: bool,
) -> Option<DayScore> {
    days_in_range(scores, from, to, skip_empty)
        .into_iter()
        .reduce(|a, b| {
            if b.score > a.score || (b.score == a.score && b.date < a.date) {
                b
            } else {
                a
            }
        })
}

pub fn worst_day(
    scores: &[DayScore],
    from: NaiveDate,
    to: NaiveDate,
    skip_empty: bool,
) -> Option<DayScore> {
    days_in_range(scores, from, to, skip_empty)
        .into_iter()
        .reduce(|a, b| {
            if b.score < a.score || (b.score == a.score && b.date < a.date) {
                b
            } else {
                a
            }
        })
}

pub fn best_weekday(
    scores: &[DayScore],
    from: NaiveDate,
    to: NaiveDate,
    skip_empty: bool,
) -> Option<(Weekday, f64)> {
    let mut acc: HashMap<Weekday, (f64, u32)> = HashMap::new();
    for d in days_in_range(scores, from, to, skip_empty) {
        let e = acc.entry(d.date.weekday()).or_insert((0.0, 0));
        e.0 += d.score;
        e.1 += 1;
    }
    acc.into_iter()
        .map(|(w, (sum, n))| (w, sum / f64::from(n)))
        .max_by(|a, b| {
            a.1.partial_cmp(&b.1)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(b.0.num_days_from_monday().cmp(&a.0.num_days_from_monday()))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }
    fn ds(date: NaiveDate, score: f64) -> DayScore {
        DayScore { date, score }
    }
    fn u(hours: f64, weight: f64, cap_h: Option<f64>) -> CategoryUsage {
        CategoryUsage {
            hours,
            weight,
            cap_h,
        }
    }
    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} != {b}");
    }

    #[test]
    fn empty_inputs() {
        close(day_score(&[], 4.0), 0.0);
        let today = d(2026, 11, 20);
        close(rolling_avg(&[], today, 7, false), 0.0);
        close(all_time_avg(&[], today, false), 0.0);
        close(ema(&[], today, 0.2, false), 0.0);
        assert_eq!(streak(&[], today, 60.0), Streak::default());
        assert!(best_day(&[], today, today, true).is_none());
        assert!(worst_day(&[], today, today, true).is_none());
        assert!(best_weekday(&[], today, today, true).is_none());
        assert!(best_day(&[], today, today - Duration::days(1), false).is_none());
    }

    #[test]
    fn single_day_score() {
        close(day_score(&[u(2.0, 1.0, None)], 4.0), 50.0);
    }

    #[test]
    fn score_is_capped_at_100() {
        close(day_score(&[u(10.0, 1.0, None)], 4.0), 100.0);
    }

    #[test]
    fn cap_is_enforced() {
        close(day_score(&[u(8.0, 0.3, Some(2.0))], 4.0), 15.0);
        close(contribution(&u(8.0, 0.3, Some(2.0))), 0.6);
    }

    #[test]
    fn zero_weight_contributes_nothing() {
        close(day_score(&[u(5.0, 0.0, None)], 4.0), 0.0);
    }

    #[test]
    fn mixed_categories_sum() {
        let s = day_score(&[u(2.0, 1.0, None), u(2.0, 0.4, None)], 4.0);
        close(s, 70.0);
    }

    #[test]
    fn bad_target_yields_zero() {
        close(day_score(&[u(2.0, 1.0, None)], 0.0), 0.0);
        close(day_score(&[u(2.0, 1.0, None)], -1.0), 0.0);
    }

    #[test]
    fn rolling_avg_counts_gaps_as_zero() {
        let today = d(2026, 11, 20);
        let s = [ds(today, 100.0), ds(d(2026, 11, 18), 50.0)];
        close(rolling_avg(&s, today, 4, false), 37.5); // (100+0+50+0)/4
    }

    #[test]
    fn rolling_avg_skip_empty() {
        let today = d(2026, 11, 20);
        let s = [ds(today, 100.0), ds(d(2026, 11, 18), 50.0)];
        close(rolling_avg(&s, today, 4, true), 75.0);
    }

    #[test]
    fn rolling_avg_window_excludes_old_days() {
        let today = d(2026, 11, 20);
        let s = [ds(d(2026, 11, 1), 100.0), ds(today, 40.0)];
        close(rolling_avg(&s, today, 7, false), 40.0 / 7.0);
        close(rolling_avg(&s, today, 0, false), 0.0);
    }

    #[test]
    fn all_time_avg_starts_at_first_entry() {
        let s = [ds(d(2026, 11, 18), 60.0), ds(d(2026, 11, 20), 90.0)];
        close(all_time_avg(&s, d(2026, 11, 20), false), 50.0); // (60+0+90)/3
        close(all_time_avg(&s, d(2026, 11, 20), true), 75.0);
    }

    #[test]
    fn ema_basics() {
        let t = d(2026, 11, 20);
        close(ema(&[ds(t, 80.0)], t, 0.2, false), 80.0);
        let s = [ds(d(2026, 11, 19), 100.0), ds(t, 0.0)];
        close(ema(&s, t, 0.2, false), 80.0);
        close(ema(&s, t, 1.0, false), 0.0);
        close(ema(&s, t, 9.0, false), 0.0); // alpha clamped
    }

    #[test]
    fn streak_across_month_boundary() {
        let s = [
            ds(d(2026, 10, 30), 70.0),
            ds(d(2026, 10, 31), 70.0),
            ds(d(2026, 11, 1), 70.0),
            ds(d(2026, 11, 2), 70.0),
        ];
        let st = streak(&s, d(2026, 11, 2), 60.0);
        assert_eq!(
            st,
            Streak {
                current: 4,
                best: 4
            }
        );
    }

    #[test]
    fn today_does_not_break_streak_yet() {
        let s = [
            ds(d(2026, 11, 18), 80.0),
            ds(d(2026, 11, 19), 80.0),
            ds(d(2026, 11, 20), 10.0),
        ];
        assert_eq!(streak(&s, d(2026, 11, 20), 60.0).current, 2);
        assert_eq!(streak(&s[..2], d(2026, 11, 20), 60.0).current, 2);
    }

    #[test]
    fn streak_breaks_after_a_missed_day() {
        let s = [ds(d(2026, 11, 17), 80.0), ds(d(2026, 11, 19), 80.0)];
        let st = streak(&s, d(2026, 11, 20), 60.0);
        assert_eq!(st.current, 1);
        assert_eq!(st.best, 1);
    }

    #[test]
    fn best_streak_can_be_in_the_past() {
        let s = [
            ds(d(2026, 11, 1), 70.0),
            ds(d(2026, 11, 2), 70.0),
            ds(d(2026, 11, 3), 70.0),
            ds(d(2026, 11, 20), 70.0),
        ];
        assert_eq!(
            streak(&s, d(2026, 11, 20), 60.0),
            Streak {
                current: 1,
                best: 3
            }
        );
    }

    #[test]
    fn threshold_is_inclusive() {
        let s = [ds(d(2026, 11, 20), 60.0)];
        assert_eq!(streak(&s, d(2026, 11, 20), 60.0).current, 1);
    }

    #[test]
    fn best_and_worst_day() {
        let s = [
            ds(d(2026, 11, 1), 40.0),
            ds(d(2026, 11, 2), 90.0),
            ds(d(2026, 11, 3), 10.0),
        ];
        let (from, to) = (d(2026, 11, 1), d(2026, 11, 3));
        assert_eq!(best_day(&s, from, to, false).unwrap().date, d(2026, 11, 2));
        assert_eq!(worst_day(&s, from, to, false).unwrap().date, d(2026, 11, 3));
    }

    #[test]
    fn best_day_tie_prefers_earlier() {
        let s = [ds(d(2026, 11, 5), 50.0), ds(d(2026, 11, 2), 50.0)];
        let (from, to) = (d(2026, 11, 2), d(2026, 11, 5));
        assert_eq!(best_day(&s, from, to, true).unwrap().date, d(2026, 11, 2));
        assert_eq!(worst_day(&s, from, to, true).unwrap().date, d(2026, 11, 2));
    }

    #[test]
    fn worst_day_includes_zero_days_unless_skipped() {
        let s = [ds(d(2026, 11, 2), 90.0), ds(d(2026, 11, 4), 10.0)];
        let (from, to) = (d(2026, 11, 1), d(2026, 11, 4));
        let worst = worst_day(&s, from, to, false).unwrap();
        assert_eq!(worst.date, d(2026, 11, 1));
        close(worst.score, 0.0);
        assert_eq!(worst_day(&s, from, to, true).unwrap().date, d(2026, 11, 4));
        assert_eq!(best_day(&s, from, to, false).unwrap().date, d(2026, 11, 2));
    }

    #[test]
    fn best_weekday_counts_zero_days_unless_skipped() {
        let s = [ds(d(2026, 11, 2), 100.0)];
        let (from, to) = (d(2026, 11, 2), d(2026, 11, 9));
        let (w, m) = best_weekday(&s, from, to, false).unwrap();
        assert_eq!(w, Weekday::Mon);
        close(m, 50.0);
        let (w, m) = best_weekday(&s, from, to, true).unwrap();
        assert_eq!(w, Weekday::Mon);
        close(m, 100.0);
    }

    #[test]
    fn best_weekday_by_mean() {
        let s = [
            ds(d(2026, 11, 2), 40.0),
            ds(d(2026, 11, 9), 60.0), // Mon mean 50
            ds(d(2026, 11, 3), 80.0), // Tue mean 80
        ];
        let (w, m) = best_weekday(&s, d(2026, 11, 2), d(2026, 11, 9), true).unwrap();
        assert_eq!(w, Weekday::Tue);
        close(m, 80.0);
    }
}
