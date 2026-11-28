use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TitleStatus {
    Ongoing,
    Finished,
    Dropped,
}

impl TitleStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            TitleStatus::Ongoing => "ongoing",
            TitleStatus::Finished => "finished",
            TitleStatus::Dropped => "dropped",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "finished" => TitleStatus::Finished,
            "dropped" => TitleStatus::Dropped,
            _ => TitleStatus::Ongoing,
        }
    }

    #[allow(dead_code)] // M4/M5.
    pub fn next(self) -> Self {
        match self {
            TitleStatus::Ongoing => TitleStatus::Finished,
            TitleStatus::Finished => TitleStatus::Dropped,
            TitleStatus::Dropped => TitleStatus::Ongoing,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Category {
    pub id: i64,
    pub name: String,
    pub weight: f64,
    pub daily_cap_h: Option<f64>,
    pub color: String,
    pub icon: String,
    pub archived: bool,
    pub sort_order: i64,
}

impl Default for Category {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            weight: 1.0,
            daily_cap_h: None,
            color: "#A78BFA".to_string(),
            icon: "•".to_string(),
            archived: false,
            sort_order: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Title {
    pub id: i64,
    pub category_id: i64,
    pub name: String,
    pub status: TitleStatus,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: i64,
    pub date: NaiveDate,
    pub title_id: i64,
    pub hours: f64,
    pub note: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EntryRow {
    pub id: i64,
    pub date: NaiveDate,
    pub hours: f64,
    pub note: Option<String>,
    pub created_at: String,
    pub title_id: i64,
    pub title_name: String,
    pub title_status: TitleStatus,
    pub category_id: i64,
    pub category_name: String,
    pub category_color: String,
    pub category_icon: String,
    pub category_weight: f64,
    pub category_cap_h: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DayScore {
    pub date: NaiveDate,
    pub score: f64,
}

#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code)] // M4/M5.
pub struct TitleWithStats {
    pub title: Title,
    pub total_hours: f64,
    pub last_logged: Option<NaiveDate>,
    pub entry_count: u32,
}

#[derive(Debug, Clone, PartialEq)]
#[allow(dead_code)] // M4/M5.
pub struct CategoryHours {
    pub category: Category,
    pub hours: f64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_round_trips() {
        for s in [
            TitleStatus::Ongoing,
            TitleStatus::Finished,
            TitleStatus::Dropped,
        ] {
            assert_eq!(TitleStatus::from_str(s.as_str()), s);
        }
        assert_eq!(TitleStatus::from_str("bogus"), TitleStatus::Ongoing);
        assert_eq!(TitleStatus::from_str(""), TitleStatus::Ongoing);
    }

    #[test]
    fn status_cycles() {
        let mut s = TitleStatus::Ongoing;
        for expected in [
            TitleStatus::Finished,
            TitleStatus::Dropped,
            TitleStatus::Ongoing,
            TitleStatus::Finished,
        ] {
            s = s.next();
            assert_eq!(s, expected);
        }
    }

    #[test]
    fn status_is_json_serialisable() {
        let s = TitleStatus::Dropped;
        assert_eq!(serde_json::to_string(&s).unwrap(), "\"Dropped\"");
        let back: TitleStatus = serde_json::from_str("\"Finished\"").unwrap();
        assert_eq!(back, TitleStatus::Finished);
    }
}
