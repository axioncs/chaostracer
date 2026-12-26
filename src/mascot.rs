use serde::Deserialize;
use std::collections::{HashMap, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mood {
    Sleepy,
    Idle,
    Scorn,
    Angry,
    Nudging,
    Happy,
    Ecstatic,
}

impl Mood {
    pub fn key(self) -> &'static str {
        match self {
            Mood::Sleepy => "sleepy",
            Mood::Idle => "idle",
            Mood::Scorn => "scorn",
            Mood::Angry => "angry",
            Mood::Nudging => "nudging",
            Mood::Happy => "happy",
            Mood::Ecstatic => "ecstatic",
        }
    }
}

pub const MASCOT_DEFAULT: &str = "nova";

pub const MASCOTS: [(&str, &str); 6] = [
    ("nova", "Nova"),
    ("camille", "Camille"),
    ("akane", "Akane"),
    ("aoi", "Aoi"),
    ("mochi", "Mochi"),
    ("violet", "Violet"),
];

pub fn is_valid_mascot(id: &str) -> bool {
    MASCOTS.iter().any(|(key, _)| *key == id)
}

/// `Blink` is only a sprite-file selector (`*_blink.png`). It is drawn as an
/// overlay on top of the base frame, never swapped in for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Frame {
    Normal,
    Blink,
    Talk,
}

/// Base frame: `Talk` alternates with `Normal` while the bubble is typing.
pub fn select_frame(has_talk: bool, typing: bool, time: f32) -> Frame {
    if has_talk && typing && ((time.max(0.0) / 0.14) as u32) & 1 == 0 {
        return Frame::Talk;
    }
    Frame::Normal
}

pub fn mood_for(score: f64, hour: u32, has_entries: bool, new_record: bool) -> Mood {
    if new_record || score >= 90.0 {
        Mood::Ecstatic
    } else if hour < 5 {
        Mood::Sleepy
    } else if hour >= 18 && score < 30.0 {
        Mood::Angry
    } else if !has_entries {
        Mood::Idle
    } else if score < 20.0 {
        Mood::Scorn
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

pub fn default_dialogues() -> &'static str {
    include_str!("../dialogues.toml")
}

impl Default for DialoguePicker {
    fn default() -> Self {
        Self::from_toml(default_dialogues()).unwrap_or(Self {
            data: DialogueFile::default(),
            history: HashMap::new(),
        })
    }
}

/// Total length of a normal blink in seconds (close, short hold, open).
const BLINK_LEN: f32 = 0.16;
/// Sleepy mascot blinks slower.
const BLINK_LEN_SLOW: f32 = 0.30;
/// Envelope split as fractions of the blink: ~50 ms close, ~20 ms hold, ~90 ms open.
const BLINK_CLOSE_END: f32 = 5.0 / 16.0;
const BLINK_HOLD_END: f32 = 7.0 / 16.0;
/// Seconds of animation time before the very first blink.
const FIRST_BLINK_AT: f32 = 3.0;
/// Gap range between blinks: MIN + rand * SPAN seconds.
const BLINK_GAP_MIN: f32 = 2.5;
const BLINK_GAP_SPAN: f32 = 3.5;
/// Chance that a blink is followed by a quick second one.
const DOUBLE_BLINK_CHANCE: f32 = 0.15;
const DOUBLE_BLINK_GAP: f32 = 0.12;
/// Vertical squash at full lid closure when no `*_blink.png` art exists.
const FALLBACK_BLINK_SQUASH: f32 = 0.02;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MascotAnim {
    pub time: f32,
    pub squash: f32,
    pub shake: f32,
    pub fade: f32,
    /// Blink progress 0..1; 1.0 means not blinking.
    pub blink: f32,
    blink_len: f32,
    next_blink: f32,
    second_blink: bool,
    pub mood: Option<Mood>,
    pub reduce_motion: bool,
}

impl Default for MascotAnim {
    fn default() -> Self {
        Self {
            time: 0.0,
            squash: 1.0,
            shake: 1.0,
            fade: 1.0,
            blink: 1.0,
            blink_len: BLINK_LEN,
            next_blink: FIRST_BLINK_AT,
            second_blink: false,
            mood: None,
            reduce_motion: false,
        }
    }
}

impl MascotAnim {
    pub fn set_mood(&mut self, mood: Mood) -> bool {
        if self.mood == Some(mood) {
            return false;
        }
        self.mood = Some(mood);
        self.fade = if self.reduce_motion { 1.0 } else { 0.0 };
        true
    }

    /// Restarts a pending crossfade while the incoming sprite is still loading.
    pub fn hold_fade(&mut self) {
        if !self.reduce_motion {
            self.fade = 0.0;
        }
    }

    pub fn new_record(&mut self) {
        self.squash = 0.0;
        self.start_blink(false);
    }

    pub fn start_blink(&mut self, slow: bool) {
        if self.reduce_motion {
            self.blink = 1.0;
            return;
        }
        self.blink = 0.0;
        self.blink_len = if slow { BLINK_LEN_SLOW } else { BLINK_LEN };
    }

    /// Starts the next blink when it is due and `allowed` (not talking, not
    /// crossfading). Gaps are randomised; sometimes a quick double blink.
    /// `rnd` returns a value in 0..1.
    pub fn update_blink(&mut self, allowed: bool, rnd: &mut impl FnMut() -> f32) {
        if self.blink < 1.0 || !allowed || self.time < self.next_blink {
            return;
        }
        let slow = self.mood == Some(Mood::Sleepy);
        let second = self.second_blink;
        self.start_blink(slow);
        if second {
            self.second_blink = false;
            self.next_blink = self.time + BLINK_GAP_MIN + rnd() * BLINK_GAP_SPAN;
        } else if rnd() < DOUBLE_BLINK_CHANCE {
            self.second_blink = true;
            self.next_blink = self.time + self.blink_len + DOUBLE_BLINK_GAP;
        } else {
            self.next_blink = self.time + BLINK_GAP_MIN + rnd() * BLINK_GAP_SPAN;
        }
    }

    pub fn on_log(&mut self, mood: Mood) {
        self.squash = 0.0;
        if mood == Mood::Angry {
            self.shake = 0.0;
        }
    }

    pub fn tick(&mut self, dt: f32) {
        self.time += dt;
        self.squash = (self.squash + dt / 0.4).min(1.0);
        self.shake = (self.shake + dt / 0.3).min(1.0);
        self.fade = (self.fade + dt / 0.25).min(1.0);
        self.blink = (self.blink + dt / self.blink_len.max(0.05)).min(1.0);
    }

    /// True while any one-shot animation is still running.
    pub fn is_animating(&self) -> bool {
        !self.reduce_motion
            && (self.squash < 1.0 || self.shake < 1.0 || self.fade < 1.0 || self.blink < 1.0)
    }

    pub fn bob(&self) -> f32 {
        if self.reduce_motion {
            return 0.0;
        }
        (self.time * std::f32::consts::TAU / 3.0).sin() * 4.0
    }

    pub fn breathing(&self) -> f32 {
        if self.reduce_motion {
            return 1.0;
        }
        1.0 + (self.time * std::f32::consts::TAU / 4.0).sin() * 0.015
    }

    pub fn scale(&self) -> (f32, f32) {
        if self.reduce_motion {
            return (1.0, 1.0);
        }
        if self.squash >= 1.0 {
            let b = self.breathing();
            return (b, b);
        }
        let t = self.squash;
        let y = if t < 0.5 {
            0.9 + (t / 0.5) * 0.18
        } else {
            1.08 - ((t - 0.5) / 0.5) * 0.08
        };
        (1.0 / y, y)
    }

    pub fn shake_offset(&self) -> f32 {
        if self.reduce_motion || self.shake >= 1.0 {
            0.0
        } else {
            (self.time * 70.0).sin() * 5.0 * (1.0 - self.shake)
        }
    }

    pub fn crossfade(&self) -> f32 {
        self.fade.clamp(0.0, 1.0)
    }

    /// Eyelid closure 0..1: smooth close, short hold, ease-out open.
    pub fn blink_amount(&self) -> f32 {
        let p = self.blink;
        if p >= 1.0 {
            return 0.0;
        }
        if p < BLINK_CLOSE_END {
            let t = p / BLINK_CLOSE_END;
            t * t * (3.0 - 2.0 * t)
        } else if p < BLINK_HOLD_END {
            1.0
        } else {
            let t = (p - BLINK_HOLD_END) / (1.0 - BLINK_HOLD_END);
            (1.0 - t) * (1.0 - t)
        }
    }

    /// Fallback when there is no blink art: a barely visible vertical squash.
    pub fn blink_scale(&self) -> f32 {
        1.0 - self.blink_amount() * FALLBACK_BLINK_SQUASH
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
    fn frame_selection() {
        assert_eq!(select_frame(false, true, 0.0), Frame::Normal);
        assert_eq!(select_frame(true, false, 0.0), Frame::Normal);
        assert_eq!(select_frame(true, true, 0.0), Frame::Talk);
        assert_eq!(select_frame(true, true, 0.14), Frame::Normal);
        assert_eq!(select_frame(true, true, 0.28), Frame::Talk);
        assert_eq!(select_frame(true, true, -1.0), Frame::Talk);
        assert_eq!(select_frame(false, true, -1.0), Frame::Normal);
    }

    #[test]
    fn mood_table() {
        assert_eq!(mood_for(95.0, 12, true, false), Mood::Ecstatic);
        assert_eq!(mood_for(90.0, 12, true, false), Mood::Ecstatic);
        assert_eq!(mood_for(10.0, 12, true, true), Mood::Ecstatic);
        assert_eq!(mood_for(89.9, 12, true, false), Mood::Happy);
        assert_eq!(mood_for(60.0, 12, true, false), Mood::Happy);
        assert_eq!(mood_for(59.9, 12, true, false), Mood::Nudging);
        assert_eq!(mood_for(30.0, 20, true, false), Mood::Nudging);
        assert_eq!(mood_for(29.9, 20, true, false), Mood::Angry);
        assert_eq!(mood_for(29.9, 18, true, false), Mood::Angry);
        assert_eq!(mood_for(29.9, 17, true, false), Mood::Nudging);
        assert_eq!(mood_for(19.9, 17, true, false), Mood::Scorn);
        assert_eq!(mood_for(5.0, 12, true, false), Mood::Scorn);
        assert_eq!(mood_for(0.0, 12, false, false), Mood::Idle);
        assert_eq!(mood_for(0.0, 17, false, false), Mood::Idle);
        assert_eq!(mood_for(0.0, 20, false, false), Mood::Angry);
        assert_eq!(mood_for(0.0, 4, false, false), Mood::Sleepy);
        assert_eq!(mood_for(0.0, 5, false, false), Mood::Idle);
        assert_eq!(mood_for(95.0, 3, true, false), Mood::Ecstatic);
        assert_eq!(mood_for(70.0, 0, true, false), Mood::Sleepy);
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

    #[test]
    fn animation_bounds() {
        let mut a = MascotAnim::default();
        for _ in 0..400 {
            assert!(a.bob().abs() <= 4.0 + 1e-6);
            a.tick(0.01);
        }
        let b = a.breathing();
        assert!((b - 1.0).abs() <= 0.015 + 1e-6);
    }

    #[test]
    fn reduce_motion_freezes_idle_motion_and_blink() {
        let mut a = MascotAnim {
            reduce_motion: true,
            ..Default::default()
        };
        a.on_log(Mood::Angry);
        a.tick(1.0);
        assert_eq!(a.bob(), 0.0);
        assert_eq!(a.breathing(), 1.0);
        assert_eq!(a.scale(), (1.0, 1.0));
        assert_eq!(a.shake_offset(), 0.0);
        a.start_blink(false);
        assert_eq!(a.blink_amount(), 0.0);
        assert!(a.set_mood(Mood::Happy));
        assert_eq!(a.crossfade(), 1.0);
        assert!(!a.is_animating());
    }

    #[test]
    fn squash_spring_keyframes() {
        let mut a = MascotAnim::default();
        a.on_log(Mood::Happy);
        assert!((a.scale().1 - 0.9).abs() < 1e-6);
        a.tick(0.2);
        assert!((a.scale().1 - 1.08).abs() < 1e-6);
        a.tick(0.2);
        assert!(a.squash >= 1.0);
        assert!((a.scale().1 - 1.0).abs() <= 0.016);
    }

    #[test]
    fn anger_shakes_and_others_do_not() {
        let mut a = MascotAnim::default();
        a.on_log(Mood::Happy);
        assert_eq!(a.shake_offset(), 0.0);
        a.on_log(Mood::Angry);
        a.tick(0.05);
        assert!(a.shake_offset().abs() > 0.0);
        a.tick(0.3);
        assert_eq!(a.shake_offset(), 0.0);
    }

    #[test]
    fn mood_change_crossfades() {
        let mut a = MascotAnim::default();
        assert!(a.set_mood(Mood::Happy));
        assert_eq!(a.crossfade(), 0.0);
        a.tick(0.125);
        assert!((a.crossfade() - 0.5).abs() < 1e-6);
        a.tick(0.125);
        assert_eq!(a.crossfade(), 1.0);
        assert!(!a.set_mood(Mood::Happy));
    }

    #[test]
    fn blink_envelope_closes_holds_and_opens() {
        let mut a = MascotAnim::default();
        assert_eq!(a.blink_amount(), 0.0);
        assert_eq!(a.blink_scale(), 1.0);
        a.start_blink(false);
        assert_eq!(a.blink_amount(), 0.0);
        a.tick(0.03);
        let closing = a.blink_amount();
        assert!(closing > 0.0 && closing < 1.0, "closing {closing}");
        a.tick(0.03);
        assert!((a.blink_amount() - 1.0).abs() < 1e-6, "hold");
        assert!(a.blink_scale() < 1.0 && a.blink_scale() >= 0.97);
        a.tick(0.05);
        let opening = a.blink_amount();
        assert!(opening > 0.0 && opening < 1.0, "opening {opening}");
        a.tick(0.1);
        assert_eq!(a.blink_amount(), 0.0);
        assert_eq!(a.blink_scale(), 1.0);
    }

    #[test]
    fn blink_scheduling_is_gated_and_randomised() {
        let mut a = MascotAnim::default();
        let mut rnd = || 0.5_f32;
        a.update_blink(true, &mut rnd);
        assert_eq!(a.blink, 1.0, "too early for the first blink");
        a.tick(3.5);
        a.update_blink(false, &mut rnd);
        assert_eq!(a.blink, 1.0, "gated while talking or crossfading");
        a.update_blink(true, &mut rnd);
        assert!(a.blink < 1.0);
        assert!((a.next_blink - a.time - 4.25).abs() < 1e-5);
        let before = a.next_blink;
        a.update_blink(true, &mut rnd);
        assert_eq!(a.next_blink, before, "no restart mid-blink");
    }

    #[test]
    fn occasional_double_blink() {
        let mut a = MascotAnim::default();
        a.tick(3.5);
        let mut seq = [0.0_f32].into_iter();
        let mut rnd = || seq.next().unwrap_or(0.5_f32);
        a.update_blink(true, &mut rnd);
        assert!(a.second_blink, "low roll schedules a second blink");
        a.tick(0.5);
        assert_eq!(a.blink, 1.0);
        a.update_blink(true, &mut rnd);
        assert!(a.blink < 1.0, "second blink follows after the gap");
        assert!(!a.second_blink);
    }

    #[test]
    fn sleepy_blinks_are_slower() {
        let mut a = MascotAnim::default();
        a.set_mood(Mood::Sleepy);
        a.tick(3.5);
        let mut rnd = || 0.5_f32;
        a.update_blink(true, &mut rnd);
        assert!(a.blink < 1.0);
        assert!(a.blink_len > BLINK_LEN);
    }

    #[test]
    fn new_record_triggers_celebration_blink() {
        let mut a = MascotAnim::default();
        a.new_record();
        assert!(a.blink < 1.0);
        assert!(a.squash < 1.0);
        assert!(a.is_animating());
    }

    #[test]
    fn embedded_dialogues_have_eight_lines_per_key() {
        let p = DialoguePicker::from_toml(default_dialogues()).unwrap();
        for mood in [
            Mood::Sleepy,
            Mood::Idle,
            Mood::Scorn,
            Mood::Angry,
            Mood::Nudging,
            Mood::Happy,
            Mood::Ecstatic,
        ] {
            assert!(p.has_mood(mood), "missing mood {}", mood.key());
            let lines = &p.data.mood[mood.key()].lines;
            assert!(
                lines.len() >= 10,
                "mood {} has {} lines",
                mood.key(),
                lines.len()
            );
        }
        for key in [
            "on_log_high_weight",
            "on_log_low_weight",
            "on_log_high_weight_low_score",
            "on_log_low_weight_low_score",
            "on_streak",
            "on_idle",
            "on_first_launch",
        ] {
            assert!(p.has_event(key), "missing event {key}");
        }
    }
}
