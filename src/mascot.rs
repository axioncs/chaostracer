#![allow(dead_code)] // M3.
use serde::Deserialize;
use std::collections::{HashMap, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mood {
    Sleepy,
    Angry,
    Nudging,
    Happy,
    Ecstatic,
}

impl Mood {
    pub fn key(self) -> &'static str {
        match self {
            Mood::Sleepy => "sleepy",
            Mood::Angry => "angry",
            Mood::Nudging => "nudging",
            Mood::Happy => "happy",
            Mood::Ecstatic => "ecstatic",
        }
    }
}

pub fn mood_for(score: f64, hour: u32, new_record: bool) -> Mood {
    if new_record || score >= 90.0 {
        Mood::Ecstatic
    } else if hour < 5 {
        Mood::Sleepy
    } else if hour >= 18 && score < 30.0 {
        Mood::Angry
    } else if score < 60.0 {
        Mood::Nudging
    } else {
        Mood::Happy
    }
}

pub const LOW_SCORE_THRESHOLD: f64 = 30.0;
pub const HIGH_WEIGHT: f64 = 0.8;
pub const LOW_WEIGHT: f64 = 0.5;

pub fn log_event_key(category_weight: f64, score: f64) -> Option<String> {
    let base = if category_weight >= HIGH_WEIGHT {
        "on_log_high_weight"
    } else if category_weight < LOW_WEIGHT {
        "on_log_low_weight"
    } else {
        return None;
    };
    if score < LOW_SCORE_THRESHOLD {
        Some(format!("{base}_low_score"))
    } else {
        Some(base.to_string())
    }
}

#[derive(Debug, Default, Deserialize)]
struct LineSet {
    #[serde(default)]
    lines: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
struct DialogueFile {
    #[serde(default)]
    mood: HashMap<String, LineSet>,
    #[serde(default)]
    event: HashMap<String, LineSet>,
}

#[derive(Debug, Clone, Default)]
pub struct Vars {
    pub hours: Option<f64>,
    pub title: String,
    pub category: String,
    pub score: Option<f64>,
    pub streak: Option<u32>,
}

fn fmt_num(x: f64) -> String {
    let r = (x * 100.0).round() / 100.0;
    if r.fract() == 0.0 {
        format!("{}", r as i64)
    } else {
        let s = format!("{r:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

pub fn fill(template: &str, v: &Vars) -> String {
    template
        .replace("{hours}", &v.hours.map(fmt_num).unwrap_or_default())
        .replace("{title}", &v.title)
        .replace("{category}", &v.category)
        .replace(
            "{score}",
            &v.score
                .map(|s| format!("{}", s.round() as i64))
                .unwrap_or_default(),
        )
        .replace(
            "{streak}",
            &v.streak.map(|s| s.to_string()).unwrap_or_default(),
        )
}

const HISTORY: usize = 3;

pub struct DialoguePicker {
    data: DialogueFile,
    history: HashMap<String, VecDeque<usize>>,
}

impl DialoguePicker {
    pub fn from_toml(src: &str) -> Result<Self, toml::de::Error> {
        Ok(Self {
            data: toml::from_str(src)?,
            history: HashMap::new(),
        })
    }

    pub fn reload(&mut self, src: &str) -> Result<(), toml::de::Error> {
        self.data = toml::from_str(src)?;
        self.history.clear();
        Ok(())
    }

    pub fn has_event(&self, key: &str) -> bool {
        self.data
            .event
            .get(key)
            .is_some_and(|s| !s.lines.is_empty())
    }

    pub fn has_mood(&self, mood: Mood) -> bool {
        self.data
            .mood
            .get(mood.key())
            .is_some_and(|s| !s.lines.is_empty())
    }

    pub fn pick_mood(
        &mut self,
        mood: Mood,
        vars: &Vars,
        rand_index: &mut impl FnMut(usize) -> usize,
    ) -> Option<String> {
        self.pick(&format!("mood.{}", mood.key()), vars, rand_index)
    }

    pub fn pick_event(
        &mut self,
        event: &str,
        vars: &Vars,
        rand_index: &mut impl FnMut(usize) -> usize,
    ) -> Option<String> {
        self.pick(&format!("event.{event}"), vars, rand_index)
    }

    pub fn pick_for(
        &mut self,
        event: Option<&str>,
        mood: Mood,
        vars: &Vars,
        rand_index: &mut impl FnMut(usize) -> usize,
    ) -> Option<String> {
        if let Some(ev) = event {
            if self.has_event(ev) {
                return self.pick_event(ev, vars, rand_index);
            }
            if let Some(base) = ev.strip_suffix("_low_score") {
                if self.has_event(base) {
                    return self.pick_event(base, vars, rand_index);
                }
            }
        }
        self.pick_mood(mood, vars, rand_index)
    }

    fn pick(
        &mut self,
        full_key: &str,
        vars: &Vars,
        rand_index: &mut impl FnMut(usize) -> usize,
    ) -> Option<String> {
        let (kind, name) = full_key.split_once('.')?;
        let set = match kind {
            "mood" => self.data.mood.get(name),
            _ => self.data.event.get(name),
        }?;
        let n = set.lines.len();
        if n == 0 {
            return None;
        }
        let hist = self.history.entry(full_key.to_string()).or_default();

        let mut candidates: Vec<usize> = (0..n).filter(|i| !hist.contains(i)).collect();
        if candidates.is_empty() {
            candidates = (0..n).filter(|i| Some(i) != hist.back()).collect();
        }
        if candidates.is_empty() {
            candidates = vec![0]; // single-line set
        }
        let idx = candidates[rand_index(candidates.len()).min(candidates.len() - 1)];

        hist.push_back(idx);
        while hist.len() > HISTORY {
            hist.pop_front();
        }
        Some(fill(&set.lines[idx], vars))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = r#"
[mood.angry]
lines = ["a1", "a2", "a3", "a4", "a5"]
[mood.happy]
lines = ["only"]
[event.on_log_high_weight]
lines = ["{hours}h of {title} in {category}, score {score}, streak {streak}, {unknown}"]
[event.on_log_low_weight]
lines = ["low"]
"#;

    fn first(_: usize) -> usize {
        0
    }

    #[test]
    fn mood_table() {
        assert_eq!(mood_for(95.0, 12, false), Mood::Ecstatic);
        assert_eq!(mood_for(90.0, 12, false), Mood::Ecstatic);
        assert_eq!(mood_for(10.0, 12, true), Mood::Ecstatic);
        assert_eq!(mood_for(89.9, 12, false), Mood::Happy);
        assert_eq!(mood_for(60.0, 12, false), Mood::Happy);
        assert_eq!(mood_for(59.9, 12, false), Mood::Nudging);
        assert_eq!(mood_for(30.0, 20, false), Mood::Nudging);
        assert_eq!(mood_for(29.9, 20, false), Mood::Angry);
        assert_eq!(mood_for(29.9, 18, false), Mood::Angry);
        assert_eq!(mood_for(29.9, 17, false), Mood::Nudging);
        assert_eq!(mood_for(0.0, 4, false), Mood::Sleepy);
        assert_eq!(mood_for(0.0, 5, false), Mood::Nudging);
        assert_eq!(mood_for(95.0, 3, false), Mood::Ecstatic);
        assert_eq!(mood_for(70.0, 0, false), Mood::Sleepy);
    }

    #[test]
    fn event_keys() {
        assert_eq!(
            log_event_key(1.0, 50.0).as_deref(),
            Some("on_log_high_weight")
        );
        assert_eq!(
            log_event_key(0.8, 50.0).as_deref(),
            Some("on_log_high_weight")
        );
        assert_eq!(
            log_event_key(0.3, 50.0).as_deref(),
            Some("on_log_low_weight")
        );
        assert_eq!(
            log_event_key(0.3, 10.0).as_deref(),
            Some("on_log_low_weight_low_score")
        );
        assert_eq!(log_event_key(0.5, 50.0), None);
        assert_eq!(log_event_key(0.79, 50.0), None);
    }

    #[test]
    fn placeholder_substitution() {
        let mut p = DialoguePicker::from_toml(SRC).unwrap();
        let v = Vars {
            hours: Some(1.5),
            title: "T".into(),
            category: "C".into(),
            score: Some(72.4),
            streak: Some(3),
        };
        let s = p.pick_event("on_log_high_weight", &v, &mut first).unwrap();
        assert_eq!(s, "1.5h of T in C, score 72, streak 3, {unknown}");
    }

    #[test]
    fn hours_formatting() {
        assert_eq!(fmt_num(2.0), "2");
        assert_eq!(fmt_num(0.25), "0.25");
        assert_eq!(fmt_num(1.5), "1.5");
    }

    #[test]
    fn no_immediate_repeat_even_with_stubborn_rng() {
        let mut p = DialoguePicker::from_toml(SRC).unwrap();
        let v = Vars::default();
        let mut prev = String::new();
        for _ in 0..50 {
            let s = p.pick_mood(Mood::Angry, &v, &mut first).unwrap();
            assert_ne!(s, prev);
            prev = s;
        }
    }

    #[test]
    fn no_repeat_within_last_three() {
        let mut p = DialoguePicker::from_toml(SRC).unwrap();
        let v = Vars::default();
        let mut out = Vec::new();
        for _ in 0..30 {
            out.push(p.pick_mood(Mood::Angry, &v, &mut first).unwrap());
        }
        for w in out.windows(4) {
            let mut set = std::collections::HashSet::new();
            assert!(
                w.iter().all(|s| set.insert(s.clone())),
                "repeat within 4: {w:?}"
            );
        }
    }

    #[test]
    fn single_line_set_still_returns() {
        let mut p = DialoguePicker::from_toml(SRC).unwrap();
        let v = Vars::default();
        assert_eq!(p.pick_mood(Mood::Happy, &v, &mut first).unwrap(), "only");
        assert_eq!(p.pick_mood(Mood::Happy, &v, &mut first).unwrap(), "only");
    }

    #[test]
    fn missing_keys_fall_back() {
        let mut p = DialoguePicker::from_toml(SRC).unwrap();
        let v = Vars::default();
        assert!(p.pick_mood(Mood::Sleepy, &v, &mut first).is_none());
        assert!(p.pick_event("nope", &v, &mut first).is_none());
        let s = p
            .pick_for(Some("nope"), Mood::Happy, &v, &mut first)
            .unwrap();
        assert_eq!(s, "only");
        let s = p
            .pick_for(
                Some("on_log_low_weight_low_score"),
                Mood::Happy,
                &v,
                &mut first,
            )
            .unwrap();
        assert_eq!(s, "low");
        let s = p
            .pick_for(Some("on_log_low_weight"), Mood::Happy, &v, &mut first)
            .unwrap();
        assert_eq!(s, "low");
        assert!(p.pick_for(None, Mood::Sleepy, &v, &mut first).is_none());
    }

    #[test]
    fn rng_out_of_range_is_clamped() {
        let mut p = DialoguePicker::from_toml(SRC).unwrap();
        let v = Vars::default();
        assert!(p.pick_mood(Mood::Angry, &v, &mut |_| 9999).is_some());
    }

    #[test]
    fn empty_and_invalid_toml() {
        let mut p = DialoguePicker::from_toml("").unwrap();
        assert!(p
            .pick_mood(Mood::Happy, &Vars::default(), &mut first)
            .is_none());
        assert!(DialoguePicker::from_toml("[mood.angry\nlines=").is_err());
        assert!(p.reload(SRC).is_ok());
        assert!(p.has_mood(Mood::Angry));
    }
}
