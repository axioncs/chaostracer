use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use chrono::{Datelike, Local, NaiveDate, Timelike};
use egui::{Id, Key, Ui};
use rand::Rng;

use crate::config::Config;
use crate::db::Db;
use crate::mascot::{self, default_dialogues, DialoguePicker, Frame, MascotAnim, Mood, Vars};
use crate::model::{Category, CategoryHours, DayScore, Entry, EntryRow};
use crate::theme::{self, Palette};
use crate::ui::widgets::{BubbleState, Confetti, Toast, Undo};
use crate::ui::{self, Screen};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatsRange {
    Days7,
    Days30,
    Days90,
}

impl StatsRange {
    pub const ALL: [Self; 3] = [Self::Days7, Self::Days30, Self::Days90];

    pub fn days(self) -> u32 {
        match self {
            Self::Days7 => 7,
            Self::Days30 => 30,
            Self::Days90 => 90,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Days7 => "7 days",
            Self::Days30 => "30 days",
            Self::Days90 => "90 days",
        }
    }
}

#[derive(Debug, Clone)]
pub struct StatsCache {
    pub range: StatsRange,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub scores: Vec<DayScore>,
    pub counts: HashMap<NaiveDate, usize>,
    pub hours: Vec<CategoryHours>,
    pub heatmap_counts: HashMap<NaiveDate, usize>,
}

#[derive(Debug, Clone)]
pub struct QuickAdd {
    pub category_idx: usize,
    pub title: String,
    pub hours: f64,
    pub validation: Option<String>,
}

impl Default for QuickAdd {
    fn default() -> Self {
        Self {
            category_idx: 0,
            title: String::new(),
            hours: 1.0,
            validation: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct EditState {
    pub id: i64,
    pub title_id: i64,
    pub title: String,
    pub hours: f64,
    pub date: NaiveDate,
    pub note: String,
    pub validation: Option<String>,
}

/// Time without a new entry before the mascot says an `on_idle` line.
const IDLE_AFTER: Duration = Duration::from_secs(30 * 60);

fn load_dialogues(path: &Path) -> DialoguePicker {
    let src = std::fs::read_to_string(path).unwrap_or_else(|_| default_dialogues().to_string());
    DialoguePicker::from_toml(&src).unwrap_or_default()
}

fn asset_root() -> PathBuf {
    resolve_asset_root(
        std::env::var("CHAOSTRACER_ASSETS").ok().as_deref(),
        option_env!("CHAOS_NIX_ASSETS"),
    )
}

/// `$CHAOSTRACER_ASSETS`, then the packaged directory baked in at build time,
/// then `./assets` for source checkouts. The working directory comes last so
/// an unrelated `assets/` folder cannot shadow an installed copy.
fn resolve_asset_root(env: Option<&str>, installed: Option<&str>) -> PathBuf {
    if let Some(path) = env.filter(|p| !p.trim().is_empty()) {
        return PathBuf::from(path);
    }
    if let Some(path) = installed.map(PathBuf::from).filter(|p| p.is_dir()) {
        return path;
    }
    PathBuf::from("assets")
}

type SpriteKey = (String, Mood, Frame);

/// State of one sprite lookup.
#[derive(Clone)]
pub enum Sprite {
    Ready(egui::TextureHandle),
    /// The PNG is being decoded on a background thread.
    Loading,
    Missing,
}

impl Sprite {
    pub fn texture(self) -> Option<egui::TextureHandle> {
        match self {
            Sprite::Ready(t) => Some(t),
            Sprite::Loading | Sprite::Missing => None,
        }
    }
}

/// What the mascot panel draws this frame. A placeholder belongs on screen only
/// when `top` is `None` and `loading` is false.
pub struct Body {
    /// Previous sprite, kept opaque underneath during a crossfade.
    pub under: Option<egui::TextureHandle>,
    pub top: Option<egui::TextureHandle>,
    pub loading: bool,
}

pub struct Sprites {
    roots: Vec<PathBuf>,
    mascot: String,
    cache: HashMap<SpriteKey, Sprite>,
    tx: Sender<(SpriteKey, Option<egui::ColorImage>)>,
    rx: Receiver<(SpriteKey, Option<egui::ColorImage>)>,
    /// Last body sprite shown at full opacity.
    shown: Option<egui::TextureHandle>,
}

fn mascot_override_root() -> Option<PathBuf> {
    crate::config::default_config_path()
        .ok()?
        .parent()
        .map(|dir| dir.join("mascots"))
}

/// Decodes the first readable candidate.
fn decode_first(paths: &[PathBuf]) -> Option<egui::ColorImage> {
    paths.iter().find_map(|path| {
        let rgba = image::open(path).ok()?.to_rgba8();
        let (w, h) = rgba.dimensions();
        Some(egui::ColorImage::from_rgba_unmultiplied(
            [w as usize, h as usize],
            rgba.as_raw(),
        ))
    })
}

fn sprite_file(mood: Mood, frame: Frame) -> String {
    let suffix = match frame {
        Frame::Normal => "",
        Frame::Blink => "_blink",
        Frame::Talk => "_talk",
    };
    format!("{}{}.png", mood.key(), suffix)
}

impl Sprites {
    fn new(mascot: &str) -> Self {
        let mut roots = Vec::new();
        if let Some(root) = mascot_override_root() {
            roots.push(root);
        }
        roots.push(asset_root().join("mascot"));
        Self::with_roots(roots, mascot)
    }

    fn with_roots(roots: Vec<PathBuf>, mascot: &str) -> Self {
        let (tx, rx) = channel();
        Self {
            roots,
            mascot: mascot.to_string(),
            cache: HashMap::new(),
            tx,
            rx,
            shown: None,
        }
    }

    /// Switches packs and frees every other pack except the fallback one.
    pub fn set_mascot(&mut self, mascot: &str) {
        if self.mascot == mascot {
            return;
        }
        self.mascot = mascot.to_string();
        self.shown = None;
        self.cache
            .retain(|(pack, _, _), _| pack == mascot || pack == crate::mascot::MASCOT_DEFAULT);
    }

    fn candidates(&self, mood: Mood, frame: Frame) -> Vec<SpriteKey> {
        let mut out = vec![(self.mascot.clone(), mood, frame)];
        if frame == Frame::Normal {
            out.push((self.mascot.clone(), Mood::Idle, Frame::Normal));
        }
        let default = crate::mascot::MASCOT_DEFAULT.to_string();
        if self.mascot != default {
            out.push((default.clone(), mood, frame));
            if frame == Frame::Normal {
                out.push((default, Mood::Idle, Frame::Normal));
            }
        }
        out
    }

    /// Uploads images the decode threads have finished.
    fn collect(&mut self, ctx: &egui::Context) {
        while let Ok((key, image)) = self.rx.try_recv() {
            // The pack may have been evicted while this was decoding.
            if !matches!(self.cache.get(&key), Some(Sprite::Loading)) {
                continue;
            }
            let slot = match image {
                Some(image) => Sprite::Ready(ctx.load_texture(
                    format!("mascot-{}-{}", key.0, sprite_file(key.1, key.2)),
                    image,
                    egui::TextureOptions::LINEAR,
                )),
                None => Sprite::Missing,
            };
            self.cache.insert(key, slot);
        }
    }

    fn load(&mut self, ctx: &egui::Context, key: SpriteKey) -> Sprite {
        if let Some(slot) = self.cache.get(&key) {
            return slot.clone();
        }
        let file = sprite_file(key.1, key.2);
        // Checking existence is cheap, so absent optional art resolves at once.
        let paths: Vec<PathBuf> = self
            .roots
            .iter()
            .map(|root| root.join(&key.0).join(&file))
            .filter(|path| path.is_file())
            .collect();
        let slot = if paths.is_empty() {
            Sprite::Missing
        } else {
            let (tx, ctx, job) = (self.tx.clone(), ctx.clone(), key.clone());
            let spawned = std::thread::Builder::new()
                .name("sprite-decode".into())
                .spawn(move || {
                    let image = decode_first(&paths);
                    // Never wake an unfocused window (see `tick_animation`).
                    if tx.send((job, image)).is_ok() && ctx.input(|i| i.focused) {
                        ctx.request_repaint();
                    }
                });
            match spawned {
                Ok(_) => Sprite::Loading,
                Err(e) => {
                    tracing::warn!("could not start sprite decode thread: {e}");
                    Sprite::Missing
                }
            }
        };
        self.cache.insert(key, slot.clone());
        slot
    }

    pub fn get_frame(&mut self, ctx: &egui::Context, mood: Mood, frame: Frame) -> Sprite {
        self.collect(ctx);
        for key in self.candidates(mood, frame) {
            match self.load(ctx, key) {
                Sprite::Missing => continue,
                found => return found,
            }
        }
        Sprite::Missing
    }

    /// Body sprite for `mood`. While it is still decoding the previous one stays
    /// up and the crossfade is held, so mood changes never blink to a placeholder.
    pub fn body(&mut self, ctx: &egui::Context, mood: Mood, anim: &mut MascotAnim) -> Body {
        let sprite = self.get_frame(ctx, mood, Frame::Normal);
        if matches!(sprite, Sprite::Loading) {
            if self.shown.is_some() {
                anim.hold_fade();
            }
            return Body {
                under: None,
                top: self.shown.clone(),
                loading: true,
            };
        }
        let top = sprite.texture();
        let under = if anim.crossfade() < 1.0 {
            self.shown.clone()
        } else {
            self.shown = top.clone();
            None
        };
        Body {
            under,
            top,
            loading: false,
        }
    }
}

pub struct App {
    pub db: Db,
    pub db_path: PathBuf,
    pub current_day: NaiveDate,
    pub config: Config,
    pub config_path: PathBuf,
    pub palette: Palette,
    pub screen: Screen,
    pub categories: Vec<Category>,
    pub all_categories: Vec<Category>,
    pub today_entries: Vec<EntryRow>,
    pub today_hours: f64,
    pub title_suggestions: Vec<String>,
    pub entry_count: i64,
    pub day_scores: Vec<DayScore>,
    pub today_score: f64,
    pub quick_add: QuickAdd,
    pub quick_add_h: f32,
    pub editing: Option<EditState>,
    pub toasts: Vec<Toast>,
    pub dialogue: DialoguePicker,
    pub dialogues_path: PathBuf,
    pub mood: Mood,
    pub forced_mood: Option<Mood>,
    pub anim: MascotAnim,
    pub bubble: Option<BubbleState>,
    pub confetti: Confetti,
    pub confetti_pending: bool,
    pub sprites: Sprites,
    pub stats_range: StatsRange,
    pub stats_cache: Option<StatsCache>,
    pub day_detail: Option<NaiveDate>,
    pub day_detail_entries: Vec<EntryRow>,
    pub library: crate::ui::library::LibraryUi,
    pub settings: crate::ui::settings::SettingsUi,
    pub last_delete: Option<Entry>,
    slide_ins: HashMap<i64, Instant>,
    last_mood_check: Instant,
    last_bubble: Instant,
    last_log: Instant,
    idle_spoken: bool,
}

impl App {
    pub fn new(db_path: &std::path::Path) -> anyhow::Result<Self> {
        let (config, config_path) = Config::load_default()?;
        Self::new_with(db_path, config, config_path)
    }

    fn new_with(
        db_path: &std::path::Path,
        config: Config,
        config_path: PathBuf,
    ) -> anyhow::Result<Self> {
        let dialogues_path = crate::config::dialogues_path()?;
        let dialogue = load_dialogues(&dialogues_path);
        let palette = Palette::default().with_accent(theme::hex(&config.accent));
        let db = Db::open(db_path)?;
        let first_launch = db.meta_get("mascot_first_launch").ok().flatten().is_none();
        if first_launch {
            let _ = db.meta_set("mascot_first_launch", "1");
        }
        let sprites = Sprites::new(&config.mascot);
        let mut app = Self {
            db,
            db_path: db_path.to_path_buf(),
            current_day: Local::now().date_naive(),
            config,
            config_path,
            palette,
            screen: Screen::Today,
            categories: Vec::new(),
            all_categories: Vec::new(),
            today_entries: Vec::new(),
            today_hours: 0.0,
            title_suggestions: Vec::new(),
            entry_count: 0,
            day_scores: Vec::new(),
            today_score: 0.0,
            quick_add: QuickAdd::default(),
            quick_add_h: 250.0,
            editing: None,
            toasts: Vec::new(),
            dialogue,
            dialogues_path,
            mood: Mood::Idle,
            forced_mood: None,
            anim: MascotAnim::default(),
            bubble: None,
            confetti: Confetti::default(),
            confetti_pending: false,
            sprites,
            stats_range: StatsRange::Days30,
            stats_cache: None,
            day_detail: None,
            day_detail_entries: Vec::new(),
            library: crate::ui::library::LibraryUi::default(),
            settings: crate::ui::settings::SettingsUi::default(),
            last_delete: None,
            slide_ins: HashMap::new(),
            last_mood_check: Instant::now(),
            last_bubble: Instant::now(),
            last_log: Instant::now(),
            idle_spoken: false,
        };
        app.refresh()?;
        // set_mood reads reduce_motion to decide on the crossfade; sync it before
        // the initial mood resolution, which should snap rather than fade in.
        app.anim.reduce_motion = app.config.reduce_motion;
        app.recompute_mood(false);
        app.anim.fade = 1.0;
        app.show_mood_line();
        if first_launch {
            app.speak_event("on_first_launch");
        }
        Ok(app)
    }

    pub fn refresh(&mut self) -> anyhow::Result<()> {
        self.stats_cache = None;
        self.all_categories = self.db.categories()?;
        self.categories = self
            .all_categories
            .iter()
            .filter(|c| !c.archived)
            .cloned()
            .collect();
        if self.categories.is_empty() {
            self.quick_add.category_idx = 0;
        } else {
            self.quick_add.category_idx =
                self.quick_add.category_idx.min(self.categories.len() - 1);
        }
        self.refresh_title_suggestions();
        self.entry_count = self.db.entry_count()?;
        self.library.refresh_from(&self.db);
        let today = self.today();
        self.today_entries = self.db.entries_in_range(today, today)?;
        self.today_hours = self.db.hours_on(today)?;
        if let Some(date) = self.day_detail {
            self.day_detail_entries = self.db.entries_in_range(date, date)?;
        }
        let from = self.db.first_entry_date()?.unwrap_or(today);
        self.day_scores = self
            .db
            .day_scores(from, today, self.config.daily_target_hours)?;
        self.today_score = self
            .day_scores
            .iter()
            .find(|d| d.date == today)
            .map(|d| d.score)
            .unwrap_or(0.0);
        Ok(())
    }

    pub fn refresh_title_suggestions(&mut self) {
        self.title_suggestions = self
            .categories
            .get(self.quick_add.category_idx)
            .and_then(|c| self.db.titles(c.id).ok())
            .map(|titles| titles.into_iter().map(|t| t.name).collect())
            .unwrap_or_default();
    }

    pub fn select_day(&mut self, date: Option<NaiveDate>) {
        if self.day_detail == date {
            return;
        }
        self.day_detail = date;
        self.day_detail_entries = date
            .and_then(|d| self.db.entries_in_range(d, d).ok())
            .unwrap_or_default();
    }

    pub fn ensure_stats(&mut self) {
        let to = self.today();
        let range = self.stats_range;
        if self
            .stats_cache
            .as_ref()
            .is_some_and(|c| c.range == range && c.to == to)
        {
            return;
        }
        let from = to - chrono::Duration::days(i64::from(range.days()) - 1);
        let load = || -> anyhow::Result<StatsCache> {
            let scores = self
                .db
                .day_scores(from, to, self.config.daily_target_hours)?;
            let counts = self.db.counts_per_date(from, to)?;
            let hours = self.db.hours_per_category(from, to)?;
            let heatmap_from = to - chrono::Duration::days(181);
            let heatmap_counts = self.db.counts_per_date(heatmap_from, to)?;
            Ok(StatsCache {
                range,
                from,
                to,
                scores,
                counts,
                hours,
                heatmap_counts,
            })
        };
        match load() {
            Ok(cache) => self.stats_cache = Some(cache),
            Err(e) => {
                self.push_error(format!("Stats failed to load: {e}"));
                self.stats_cache = Some(StatsCache {
                    range,
                    from,
                    to,
                    scores: Vec::new(),
                    counts: HashMap::new(),
                    hours: Vec::new(),
                    heatmap_counts: HashMap::new(),
                });
            }
        }
    }

    pub fn today(&self) -> NaiveDate {
        self.current_day
    }

    pub fn check_day_rollover(&mut self, now: NaiveDate) {
        if now == self.current_day {
            return;
        }
        self.current_day = now;
        if let Err(e) = self.refresh() {
            self.push_error(format!("Refresh failed: {e}"));
        }
        self.stats_cache = None;
        self.day_detail = None;
        self.day_detail_entries.clear();
        self.recompute_mood(false);
    }

    pub fn push_toast(&mut self, message: impl Into<String>) {
        self.toasts.push(Toast::new(message));
    }

    pub fn push_error(&mut self, message: impl Into<String>) {
        let message = message.into();
        tracing::error!("{message}");
        self.toasts.push(Toast::new(message));
    }

    pub fn quick_add_titles(&self) -> &[String] {
        &self.title_suggestions
    }

    pub fn submit_quick_add(&mut self) -> bool {
        let title = self.quick_add.title.trim().to_string();
        let Some(cat) = self.categories.get(self.quick_add.category_idx) else {
            self.quick_add.validation = Some("Select a category first.".to_string());
            return false;
        };
        if title.is_empty() {
            self.quick_add.validation = Some("Enter a title.".to_string());
            return false;
        }
        if !self.quick_add.hours.is_finite()
            || !(self.quick_add.hours > 0.0 && self.quick_add.hours <= 24.0)
        {
            self.quick_add.validation = Some("Hours must be in (0, 24].".to_string());
            return false;
        }
        let date = self.today();
        let category_id = cat.id;
        let category_name = cat.name.clone();
        let category_weight = cat.weight;
        let hours = self.quick_add.hours;
        let prev_best =
            crate::scoring::streak(&self.day_scores, self.today(), self.config.streak_threshold)
                .best;
        let result = self
            .db
            .add_entry_ensuring_title(date, category_id, &title, hours, None);

        match result {
            Ok(id) => {
                self.slide_ins.insert(id, Instant::now());
                self.last_log = Instant::now();
                self.idle_spoken = false;
                self.quick_add.title.clear();
                self.quick_add.hours = 1.0;
                self.quick_add.validation = None;
                self.push_toast(format!("Added {title} to {category_name}"));
                if let Err(e) = self.refresh() {
                    self.push_error(format!("Refresh failed: {e}"));
                }
                let now = crate::scoring::streak(
                    &self.day_scores,
                    self.today(),
                    self.config.streak_threshold,
                );
                let new_record = now.best > prev_best;
                self.recompute_mood(new_record);
                self.anim.on_log(self.mood);
                let vars = Vars {
                    hours: Some(hours),
                    title: title.clone(),
                    category: category_name.clone(),
                    score: Some(self.today_score),
                    streak: Some(now.current),
                };
                let event = mascot::log_event_key(category_weight, self.today_score);
                if new_record {
                    self.speak_event_with("on_streak", &vars);
                    self.anim.new_record();
                } else {
                    let line = self.pick_line(event.as_deref(), &vars);
                    self.speak(line);
                }
                true
            }
            Err(e) => {
                self.quick_add.validation = Some(e.to_string());
                false
            }
        }
    }

    pub fn clear_quick_add(&mut self) {
        self.quick_add.title.clear();
        self.quick_add.hours = 1.0;
        self.quick_add.validation = None;
    }

    pub fn delete_entry(&mut self, id: i64) {
        let entry = match self.db.entry(id) {
            Ok(Some(e)) => e,
            Ok(None) => return,
            Err(e) => {
                self.push_error(format!("Delete failed: {e}"));
                return;
            }
        };
        if let Err(e) = self.db.delete_entry(id) {
            self.push_error(format!("Delete failed: {e}"));
            return;
        }
        self.slide_ins.remove(&id);
        self.last_delete = Some(entry.clone());
        self.toasts
            .push(Toast::new("Entry deleted").with_undo(Undo::RestoreEntry(entry)));
        if let Err(e) = self.refresh() {
            self.push_error(format!("Refresh failed: {e}"));
        }
        self.recompute_mood(false);
    }

    pub fn begin_edit(&mut self, id: i64) {
        match self.db.entry(id) {
            Ok(Some(e)) => {
                let title_name = self
                    .db
                    .title(e.title_id)
                    .ok()
                    .flatten()
                    .map(|t| t.name)
                    .unwrap_or_default();
                self.editing = Some(EditState {
                    id,
                    title_id: e.title_id,
                    title: title_name,
                    hours: e.hours,
                    date: e.date,
                    note: e.note.unwrap_or_default(),
                    validation: None,
                });
            }
            Ok(None) => {}
            Err(e) => self.push_toast(format!("Could not open entry: {e}")),
        }
    }

    pub fn save_edit(&mut self, edit: EditState) {
        if !edit.hours.is_finite() || !(edit.hours > 0.0 && edit.hours <= 24.0) {
            self.push_toast("Hours must be in (0, 24].");
            return;
        }
        let entry = Entry {
            id: edit.id,
            date: edit.date,
            title_id: edit.title_id,
            hours: edit.hours,
            note: if edit.note.trim().is_empty() {
                None
            } else {
                Some(edit.note.trim().to_string())
            },
            created_at: self
                .db
                .entry(edit.id)
                .ok()
                .flatten()
                .map(|e| e.created_at)
                .unwrap_or_default(),
        };
        match self.db.update_entry(&entry) {
            Ok(()) => {
                self.editing = None;
                self.push_toast("Entry updated");
                if let Err(e) = self.refresh() {
                    self.push_error(format!("Refresh failed: {e}"));
                }
                self.recompute_mood(false);
            }
            Err(e) => self.push_error(format!("Update failed: {e}")),
        }
    }

    fn apply_undo(&mut self, undo: Undo) {
        match undo {
            Undo::RestoreEntry(e) => match self.db.restore_entry(&e) {
                Ok(()) => {
                    if self
                        .last_delete
                        .as_ref()
                        .is_some_and(|last| last.created_at == e.created_at)
                    {
                        self.last_delete = None;
                    }
                    self.push_toast("Entry restored");
                    if let Err(e) = self.refresh() {
                        self.push_error(format!("Refresh failed: {e}"));
                    }
                    self.recompute_mood(false);
                }
                Err(_) => self.push_toast("Nothing to restore"),
            },
        }
    }

    pub fn slide_offset(&mut self, id: i64, ctx: &egui::Context) -> f32 {
        let Some(start) = self.slide_ins.get(&id).copied() else {
            return 0.0;
        };
        let t = if self.config.reduce_motion || !ctx.input(|i| i.focused) {
            1.0
        } else {
            (start.elapsed().as_secs_f32() / 0.15).clamp(0.0, 1.0)
        };
        if t < 1.0 {
            ctx.request_repaint_after(Duration::from_millis(16));
            40.0 * (1.0 - t)
        } else {
            self.slide_ins.remove(&id);
            0.0
        }
    }

    fn pick_line(&mut self, event: Option<&str>, vars: &Vars) -> Option<String> {
        let mood = self.mood;
        let mut f = |n: usize| rand::rng().random_range(0..n);
        self.dialogue.pick_for(event, mood, vars, &mut f)
    }

    fn speak(&mut self, line: Option<String>) {
        if self.config.mascot_enabled {
            self.bubble = line.map(BubbleState::new);
        }
    }

    fn show_mood_line(&mut self) {
        if !self.config.mascot_enabled {
            self.bubble = None;
            return;
        }
        let vars = self.vars();
        let line = self.pick_line(None, &vars);
        self.bubble = line.map(BubbleState::mood_line);
    }

    fn vars(&self) -> Vars {
        let streak =
            crate::scoring::streak(&self.day_scores, self.today(), self.config.streak_threshold);
        Vars {
            hours: None,
            title: String::new(),
            category: String::new(),
            score: Some(self.today_score),
            streak: Some(streak.current),
        }
    }

    pub fn speak_event(&mut self, key: &str) {
        let vars = self.vars();
        let line = self.pick_line(Some(key), &vars);
        self.speak(line);
    }

    fn speak_event_with(&mut self, key: &str, vars: &Vars) {
        let line = self.pick_line(Some(key), vars);
        self.speak(line);
    }

    /// Speaks one `on_idle` line per quiet stretch, only while it can be seen.
    fn maybe_speak_idle(&mut self, focused: bool) {
        let visible = focused && self.screen == Screen::Today && self.config.mascot_enabled;
        let free = self.bubble.as_ref().is_none_or(|b| b.persistent);
        if !visible || !free || self.idle_spoken || self.last_log.elapsed() < IDLE_AFTER {
            return;
        }
        self.idle_spoken = true;
        let mut vars = self.vars();
        // The idle lines read `{score}` as the distance left to a full score.
        vars.score = Some(100.0 - self.today_score);
        vars.category = self
            .categories
            .get(self.quick_add.category_idx)
            .map(|c| c.name.clone())
            .unwrap_or_default();
        self.speak_event_with("on_idle", &vars);
    }

    pub fn recompute_mood(&mut self, new_record: bool) {
        let hour = Local::now().hour();
        let has_entries = !self.today_entries.is_empty();
        let mood = self
            .forced_mood
            .unwrap_or_else(|| mascot::mood_for(self.today_score, hour, has_entries, new_record));
        let changed = mood != self.mood;
        if changed {
            self.anim.set_mood(mood);
            if mood == Mood::Ecstatic {
                self.confetti_pending = true;
            }
        }
        self.mood = mood;
        if changed && self.bubble.as_ref().is_none_or(|b| b.persistent) {
            self.show_mood_line();
            self.last_bubble = Instant::now();
        }
    }

    pub fn reload_dialogues(&mut self) {
        let src = std::fs::read_to_string(&self.dialogues_path)
            .unwrap_or_else(|_| default_dialogues().to_string());
        match self.dialogue.reload(&src) {
            Ok(()) => {
                let missing = [
                    Mood::Sleepy,
                    Mood::Idle,
                    Mood::Scorn,
                    Mood::Angry,
                    Mood::Nudging,
                    Mood::Happy,
                    Mood::Ecstatic,
                ]
                .iter()
                .any(|m| !self.dialogue.has_mood(*m));
                if missing {
                    self.push_toast("Dialogues reloaded; some moods have no lines");
                } else {
                    self.push_toast("Dialogues reloaded");
                }
                if self.bubble.as_ref().is_none_or(|b| b.persistent) {
                    self.show_mood_line();
                }
            }
            Err(e) => self.push_error(format!("Dialogue reload failed: {e}")),
        }
    }

    pub fn force_mood(&mut self, mood: Mood) {
        self.forced_mood = Some(mood);
        self.recompute_mood(false);
    }

    pub fn clear_forced_mood(&mut self) {
        self.forced_mood = None;
        self.recompute_mood(false);
    }

    pub fn set_mascot(&mut self, id: &str) {
        if !mascot::is_valid_mascot(id) {
            return;
        }
        self.config.mascot = id.to_string();
        self.sprites.set_mascot(id);
        self.save_config();
    }

    pub fn apply_theme(&mut self, ctx: &egui::Context) {
        self.palette = Palette::default()
            .with_accent(theme::hex(&self.config.accent))
            .with_card_radius(self.config.card_radius as f32);
        theme::set_text_scale(self.config.text_scale as f32);
        ctx.set_zoom_factor(self.config.ui_scale as f32);
        ctx.set_global_style(theme::style(
            &self.palette,
            self.config.text_scale as f32,
            self.config.density.factor(),
        ));
    }

    // Adopt egui's keyboard zoom (Ctrl +/-, applied end of pass) into config.
    fn sync_zoom_factor(&mut self, ctx: &egui::Context) {
        let zoom = ctx.zoom_factor();
        let clamped = zoom.clamp(0.8, 2.0);
        if (f64::from(zoom) - self.config.ui_scale).abs() > 1e-4 {
            self.config.ui_scale = f64::from(clamped);
            if zoom != clamped {
                ctx.set_zoom_factor(clamped);
            }
            self.save_config();
        }
    }

    pub fn save_config(&mut self) {
        if let Err(e) = self.config.save(&self.config_path) {
            self.push_error(format!("Config save failed: {e}"));
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let ctrl = ctx.input(|i| i.modifiers.ctrl || i.modifiers.command);
        if !ctrl {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::N)) {
            self.screen = Screen::Today;
            ctx.memory_mut(|m| m.request_focus(Id::unique("quick-add-title")));
        }
        for (key, screen) in [
            (Key::Num1, Screen::Today),
            (Key::Num2, Screen::Stats),
            (Key::Num3, Screen::Library),
            (Key::Num4, Screen::Settings),
        ] {
            if ctx.input(|i| i.key_pressed(key)) {
                self.screen = screen;
            }
        }
        if ctx.input(|i| i.key_pressed(Key::Z)) && !ctx.egui_wants_keyboard_input() {
            if let Some(entry) = self.last_delete.clone() {
                self.apply_undo(Undo::RestoreEntry(entry));
            }
        }
    }

    fn tick_animation(&mut self, ctx: &egui::Context) {
        self.check_day_rollover(Local::now().date_naive());
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        self.anim.tick(dt);
        self.confetti.tick(dt);
        if self.last_mood_check.elapsed() >= Duration::from_secs(60) {
            self.last_mood_check = Instant::now();
            self.recompute_mood(false);
        }
        // Blinks are scheduled by the animation itself (random 2.5-6 s gaps, the
        // odd double blink). Hold them back while the bubble is typing or a mood
        // crossfade is running so they never stack with other frame changes.
        let typing = self.bubble.as_ref().is_some_and(|b| !b.skipped);
        self.anim.reduce_motion = self.config.reduce_motion;
        let can_blink = self.config.mascot_enabled
            && !self.config.reduce_motion
            && !typing
            && self.anim.crossfade() >= 1.0;
        let mut rnd = || rand::rng().random::<f32>();
        self.anim.update_blink(can_blink, &mut rnd);
        if self.config.mascot_enabled && self.bubble.is_none() {
            self.show_mood_line();
            if self.bubble.is_some() {
                self.last_bubble = Instant::now();
            }
        }
        let showing_mood = self.bubble.as_ref().is_none_or(|b| b.persistent);
        if self.config.mascot_enabled
            && showing_mood
            && self.last_bubble.elapsed() >= Duration::from_secs(self.config.bubble_interval_secs)
        {
            self.last_bubble = Instant::now();
            self.show_mood_line();
        }
        if self.bubble.as_ref().is_some_and(|b| b.expired()) {
            self.show_mood_line();
            self.last_bubble = Instant::now();
        }
        let focused = ctx.input(|i| i.focused);
        self.maybe_speak_idle(focused);
        if !focused {
            // Repainting an invisible surface stalls in swap_buffers and kills
            // the event loop, so compositors ping-flag us as unresponsive.
            // Everything below is catch-up-safe on the next focused frame.
            return;
        }
        let still = self.config.reduce_motion
            && self
                .bubble
                .as_ref()
                .is_none_or(|b| b.persistent && b.skipped);
        let cadence = if self.wants_idle_animation(focused) && !still {
            // Full frame rate only while a one-shot animation (blink, squash,
            // fade, shake) is running; the idle bob is fine at ~30 fps.
            if self.anim.is_animating() {
                Duration::from_millis(16)
            } else {
                Duration::from_millis(33)
            }
        } else {
            Duration::from_secs(1)
        };
        ctx.request_repaint_after(cadence);
    }

    fn wants_idle_animation(&self, focused: bool) -> bool {
        self.screen == Screen::Today && self.config.mascot_enabled && focused
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let pal = self.palette;
        let mut next = self.screen;
        egui::Panel::top("sidebar")
            .frame(
                egui::Frame::NONE
                    .fill(egui::Color32::TRANSPARENT)
                    .inner_margin(egui::Margin::symmetric(24, 14)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui::widgets::logo(ui, 34.0, &pal);
                    ui.label(
                        theme::heavy("ChaosTracer")
                            .size(theme::fs(22.0))
                            .color(pal.text),
                    );
                    ui.add_space(18.0);
                    for s in Screen::ALL {
                        let active = self.screen == s;
                        let resp = if active {
                            ui::widgets::pill_button(
                                ui,
                                s.label(),
                                theme::readable_on(pal.accent),
                                pal.accent,
                                theme::brighten(pal.accent, 0.1),
                                pal.accent,
                            )
                        } else {
                            ui::widgets::pill_button(
                                ui,
                                s.label(),
                                pal.text_dim,
                                pal.surface,
                                pal.surface_hover,
                                pal.surface,
                            )
                        };
                        if resp.clicked() {
                            next = s;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let t = if self.entry_count == 1 {
                            "1 entry".to_string()
                        } else {
                            format!("{} entries", self.entry_count)
                        };
                        ui::widgets::pill(ui, &t, pal.text_dim);
                    });
                });
            });
        self.screen = next;
    }

    fn edit_modal(&mut self, ctx: &egui::Context) {
        let Some(edit) = self.editing.clone() else {
            return;
        };
        let title = edit.title;
        let mut hours = edit.hours;
        let date = edit.date;
        let mut picked = picked_date(date);
        let mut note = edit.note;
        let validation = edit.validation;
        let mut save = false;
        let mut cancel = false;
        let mut open = true;
        let pal = self.palette;
        egui::Window::new("Edit entry")
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(egui::RichText::new("Title (rename in Library)").color(pal.text_dim));
                ui.label(&title);
                ui.label("Hours");
                ui.horizontal(|ui| {
                    if ui.button("−").clicked() {
                        hours = (hours - 0.25).max(0.25);
                    }
                    ui.add(
                        egui::DragValue::new(&mut hours)
                            .speed(0.05)
                            .range(0.25..=24.0)
                            .fixed_decimals(2)
                            .suffix(" h"),
                    );
                    if ui.button("+").clicked() {
                        hours = (hours + 0.25).min(24.0);
                    }
                });
                ui.label("Date");
                ui.add(egui_extras::DatePickerButton::new(&mut picked).id_salt("edit-date"));
                ui.label("Note");
                ui.text_edit_singleline(&mut note);
                if let Some(v) = &validation {
                    ui.label(egui::RichText::new(v).color(pal.danger));
                }
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        save = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if !open {
            cancel = true;
        }
        if cancel {
            self.editing = None;
            return;
        }
        // Widgets edit locals; store them or they reset on the next frame.
        let state = EditState {
            id: edit.id,
            title_id: edit.title_id,
            title,
            hours,
            date: naive_date(picked),
            note,
            validation,
        };
        self.editing = Some(state.clone());
        if save {
            self.save_edit(state);
        }
    }
}

fn picked_date(d: NaiveDate) -> jiff::civil::Date {
    jiff::civil::Date::new(d.year() as i16, d.month() as i8, d.day() as i8)
        .expect("database date is valid")
}

fn naive_date(d: jiff::civil::Date) -> NaiveDate {
    NaiveDate::from_ymd_opt(d.year() as i32, d.month() as u32, d.day() as u32)
        .expect("picker date is valid")
}

impl App {
    pub fn logic(&mut self, ctx: &egui::Context) {
        self.sync_zoom_factor(ctx);
        self.handle_shortcuts(ctx);
        self.tick_animation(ctx);
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui::widgets::background_gradient(&ctx, &self.palette);

        self.sidebar(ui);

        let screen = self.screen;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                left: 24,
                right: 24,
                top: 8,
                bottom: 20,
            }))
            .show(ui, |ui: &mut Ui| match screen {
                Screen::Today => ui::today::show(self, ui),
                Screen::Stats => ui::stats::show(self, ui),
                Screen::Library => ui::library::show(self, ui),
                Screen::Settings => ui::settings::show(self, ui),
            });

        self.edit_modal(&ctx);

        let mut toasts = std::mem::take(&mut self.toasts);
        let pal = self.palette;
        ui::widgets::toast_stack(&ctx, &mut toasts, &pal, |undo| self.apply_undo(undo));
        self.toasts = toasts;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::widgets::Undo;

    fn test_app(name: &str) -> App {
        let path =
            std::env::temp_dir().join(format!("ct-app-{}-{name}.sqlite", std::process::id()));
        let config =
            std::env::temp_dir().join(format!("ct-app-{}-{name}.toml", std::process::id()));
        for p in [&path, &config] {
            let _ = std::fs::remove_file(p);
        }
        App::new_with(&path, Config::default(), config).expect("app with temp db and config")
    }

    #[test]
    fn startup_mood_snaps_without_crossfade() {
        let app = test_app("startup-snap");
        assert_eq!(app.anim.crossfade(), 1.0, "initial mood must not crossfade");
    }

    #[test]
    fn quick_add_creates_entry_and_updates_score() {
        let mut app = test_app("add");
        assert_eq!(app.entry_count, 0);
        app.quick_add.title = "Unit Test Title".into();
        app.quick_add.hours = 2.0;
        assert!(app.submit_quick_add());
        assert_eq!(app.entry_count, 1);
        assert!(
            (app.today_score - 50.0).abs() < 1e-9,
            "score {}",
            app.today_score
        );
        assert!(app.quick_add.title.is_empty());
        assert!(!app.submit_quick_add());
        assert!(app.quick_add.validation.is_some());
    }

    #[test]
    fn quick_add_zero_hours_rejected_without_orphan_title() {
        let mut app = test_app("zero-hours");
        let cat = app.db.categories().unwrap()[0].id;
        app.quick_add.title = "Zero".into();
        app.quick_add.hours = 0.0;
        assert!(!app.submit_quick_add());
        assert_eq!(
            app.quick_add.validation.as_deref(),
            Some("Hours must be in (0, 24].")
        );
        assert!(app
            .db
            .title_by_name_in_category(cat, "Zero")
            .unwrap()
            .is_none());
        assert_eq!(app.entry_count, 0);
    }

    #[test]
    fn delete_then_undo_restores_exact_entry() {
        let mut app = test_app("undo");
        app.quick_add.title = "Undo Me".into();
        app.quick_add.hours = 3.0;
        assert!(app.submit_quick_add());
        let entry = app.db.entries_for_date(app.today()).unwrap()[0].clone();
        let original_id = entry.id;
        let original_created = entry.created_at.clone();

        app.delete_entry(entry.id);
        assert_eq!(app.entry_count, 0);
        let Undo::RestoreEntry(restored) = app
            .toasts
            .iter()
            .rev()
            .find_map(|t| t.undo.clone())
            .expect("delete must offer Undo");

        app.apply_undo(Undo::RestoreEntry(restored));
        assert_eq!(app.entry_count, 1);
        let again = app.db.entries_for_date(app.today()).unwrap()[0].clone();
        assert_eq!(again.id, original_id);
        assert_eq!(again.created_at, original_created);
        assert!((again.hours - 3.0).abs() < 1e-9);
    }

    #[test]
    fn editing_an_entry_persists() {
        let mut app = test_app("edit");
        app.quick_add.title = "Edit Me".into();
        app.quick_add.hours = 1.0;
        assert!(app.submit_quick_add());
        let id = app.db.entries_for_date(app.today()).unwrap()[0].id;
        app.begin_edit(id);
        let mut edit = app.editing.clone().expect("edit state");
        edit.hours = 4.0;
        app.save_edit(edit);
        assert!(app.editing.is_none());
        let e = app.db.entry(id).unwrap().unwrap();
        assert!((e.hours - 4.0).abs() < 1e-9);
        assert!(
            (app.today_score - 100.0).abs() < 1e-9,
            "score {}",
            app.today_score
        );
    }

    #[test]
    fn refresh_loads_full_first_entry_history() {
        let mut app = test_app("history");
        let cat = app.db.categories().unwrap()[0].id;
        let title = app.db.ensure_title(cat, "Long run").unwrap();
        let today = app.today();
        for days_ago in 0..45 {
            app.db
                .insert_entry(today - chrono::Duration::days(days_ago), title, 3.0, None)
                .unwrap();
        }
        app.refresh().unwrap();
        assert_eq!(app.day_scores.len(), 45);
        let st = crate::scoring::streak(&app.day_scores, today, app.config.streak_threshold);
        assert_eq!(st.current, 45);
        assert_eq!(st.best, 45);
        let avg = crate::scoring::all_time_avg(&app.day_scores, today, false);
        assert!((avg - 75.0).abs() < 1e-9, "avg {avg}");
    }

    #[test]
    fn idle_repaint_policy() {
        let app = test_app("idle");
        assert!(app.wants_idle_animation(true));
        assert!(!app.wants_idle_animation(false));
        let mut off = test_app("idle-off");
        off.config.mascot_enabled = false;
        assert!(!off.wants_idle_animation(true));
        let mut other = test_app("idle-screen");
        other.screen = Screen::Settings;
        assert!(!other.wants_idle_animation(true));
    }

    #[test]
    fn mood_line_is_always_shown_and_follows_mood() {
        fn filled(mood_key: &str, vars: &Vars) -> Vec<String> {
            let doc: toml::Value = toml::from_str(crate::mascot::default_dialogues()).unwrap();
            doc["mood"][mood_key]["lines"]
                .as_array()
                .unwrap()
                .iter()
                .map(|l| crate::mascot::fill(l.as_str().unwrap(), vars))
                .collect()
        }
        let mut app = test_app("mood-line");
        app.dialogue = DialoguePicker::from_toml(default_dialogues()).unwrap();
        app.bubble = None;
        app.show_mood_line();
        let b = app.bubble.as_ref().expect("mood line shown");
        assert!(b.persistent);
        let start_key = app.mood.key();
        assert!(
            filled(start_key, &app.vars()).contains(&b.text),
            "{}",
            b.text
        );
        app.force_mood(Mood::Angry);
        let b = app.bubble.as_ref().expect("mood line after change");
        assert!(b.persistent);
        assert!(filled("angry", &app.vars()).contains(&b.text), "{}", b.text);
        app.speak_event("on_streak");
        assert!(!app.bubble.as_ref().unwrap().persistent);
    }

    #[test]
    fn stats_cache_invalidated_on_write() {
        let mut app = test_app("cache");
        app.ensure_stats();
        assert!(app.stats_cache.is_some());
        app.quick_add.title = "Cached".into();
        app.quick_add.hours = 1.0;
        assert!(app.submit_quick_add());
        assert!(app.stats_cache.is_none());
    }

    fn wait_sprite(sprites: &mut Sprites, ctx: &egui::Context, mood: Mood, frame: Frame) -> Sprite {
        let start = Instant::now();
        loop {
            match sprites.get_frame(ctx, mood, frame) {
                Sprite::Loading => {
                    assert!(start.elapsed() < Duration::from_secs(10), "decode hung");
                    std::thread::sleep(Duration::from_millis(1));
                }
                done => return done,
            }
        }
    }

    fn sprite_dir(name: &str, files: &[&str]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ct-sprites-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for file in files {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            image::RgbaImage::from_pixel(2, 2, image::Rgba([0, 255, 0, 255]))
                .save(path)
                .unwrap();
        }
        dir
    }

    #[test]
    fn asset_root_order_is_env_installed_then_local() {
        let installed = sprite_dir("installed", &["keep.png"]);
        let installed_str = installed.to_str().unwrap();
        assert_eq!(
            resolve_asset_root(Some("/custom"), Some(installed_str)),
            PathBuf::from("/custom")
        );
        assert_eq!(
            resolve_asset_root(Some("  "), Some(installed_str)),
            installed
        );
        // `cargo test` runs in the crate root, where ./assets exists.
        assert_eq!(resolve_asset_root(None, Some(installed_str)), installed);
        assert_eq!(
            resolve_asset_root(None, Some("/nonexistent-chaostracer")),
            PathBuf::from("assets")
        );
        assert_eq!(resolve_asset_root(None, None), PathBuf::from("assets"));
        let _ = std::fs::remove_dir_all(&installed);
    }

    #[test]
    fn pack_switch_evicts_all_but_current_and_fallback() {
        let dir = sprite_dir(
            "evict",
            &["nova/happy.png", "akane/happy.png", "aoi/happy.png"],
        );
        let ctx = egui::Context::default();
        let mut sprites = Sprites::with_roots(vec![dir.clone()], "nova");
        for pack in ["nova", "akane", "aoi"] {
            sprites.set_mascot(pack);
            wait_sprite(&mut sprites, &ctx, Mood::Happy, Frame::Normal);
        }
        let packs = |s: &Sprites| {
            let mut p: Vec<String> = s.cache.keys().map(|k| k.0.clone()).collect();
            p.sort();
            p.dedup();
            p
        };
        assert_eq!(packs(&sprites), ["aoi", "nova"]);
        sprites.set_mascot("akane");
        assert_eq!(packs(&sprites), ["nova"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn evicted_decode_results_are_dropped() {
        let dir = sprite_dir("late", &["akane/happy.png"]);
        let ctx = egui::Context::default();
        let mut sprites = Sprites::with_roots(vec![dir.clone()], "akane");
        assert!(matches!(
            sprites.get_frame(&ctx, Mood::Happy, Frame::Normal),
            Sprite::Loading
        ));
        sprites.set_mascot("aoi");
        // Wait for the worker, then hand its result back for collection.
        let late = sprites.rx.recv_timeout(Duration::from_secs(10)).unwrap();
        sprites.tx.send(late).unwrap();
        sprites.collect(&ctx);
        assert!(sprites.cache.keys().all(|k| k.0 != "akane"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_art_falls_back_to_idle() {
        let dir = sprite_dir("corrupt", &["nova/idle.png"]);
        std::fs::write(dir.join("nova/happy.png"), "not a png").unwrap();
        let ctx = egui::Context::default();
        let mut sprites = Sprites::with_roots(vec![dir.clone()], "nova");
        let sprite = wait_sprite(&mut sprites, &ctx, Mood::Happy, Frame::Normal);
        assert!(matches!(sprite, Sprite::Ready(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mood_change_keeps_previous_sprite_until_the_next_is_ready() {
        let dir = sprite_dir("hold", &["nova/happy.png", "nova/angry.png"]);
        let ctx = egui::Context::default();
        let mut sprites = Sprites::with_roots(vec![dir.clone()], "nova");
        let mut anim = MascotAnim::default();

        // First load: nothing to hold, and no placeholder either.
        let body = sprites.body(&ctx, Mood::Happy, &mut anim);
        assert!(body.loading && body.top.is_none());
        assert_eq!(anim.crossfade(), 1.0);
        wait_sprite(&mut sprites, &ctx, Mood::Happy, Frame::Normal);
        let happy = sprites.body(&ctx, Mood::Happy, &mut anim).top.unwrap();

        anim.set_mood(Mood::Angry);
        anim.tick(0.1);
        let body = sprites.body(&ctx, Mood::Angry, &mut anim);
        assert!(body.loading);
        assert_eq!(body.top.unwrap().id(), happy.id());
        assert_eq!(anim.crossfade(), 0.0, "fade waits for the art");

        wait_sprite(&mut sprites, &ctx, Mood::Angry, Frame::Normal);
        let body = sprites.body(&ctx, Mood::Angry, &mut anim);
        assert!(!body.loading);
        assert_eq!(body.under.unwrap().id(), happy.id());
        assert_ne!(body.top.unwrap().id(), happy.id());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn replace_import_backs_up_the_data_it_removes() {
        let mut app = test_app("replace-backup");
        let dir = exp_dir("replace-backup");
        app.db_path = dir.join("data/db.sqlite");
        let empty = exp_file(&app, &dir, "empty.json");
        let cat = app.db.categories().unwrap()[0].id;
        let title = app.db.ensure_title(cat, "Keep me").unwrap();
        app.db.insert_entry(app.today(), title, 3.0, None).unwrap();
        let file = crate::export::load(&empty).unwrap();
        let backups = || match std::fs::read_dir(dir.join("data")) {
            Ok(it) => it.map(|e| e.unwrap().path()).collect(),
            Err(_) => Vec::new(),
        };

        let mode = crate::db::ImportMode::Merge;
        let run = crate::export::dry_run(&app.db, &app.config, &file, mode).unwrap();
        crate::export::apply(&mut app, &file, &run).unwrap();
        assert!(backups().is_empty(), "merge deletes nothing");

        let mode = crate::db::ImportMode::Replace;
        let run = crate::export::dry_run(&app.db, &app.config, &file, mode).unwrap();
        crate::export::apply(&mut app, &file, &run).unwrap();
        assert_eq!(app.db.entry_count().unwrap(), 0);
        let found = backups();
        assert_eq!(found.len(), 1);
        let saved = crate::export::load(&found[0]).unwrap();
        assert_eq!(saved.entries.len(), 1);
        assert_eq!(saved.entries[0].title_name, "Keep me");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn replace_import_aborts_when_the_backup_fails() {
        let mut app = test_app("replace-nobackup");
        let dir = exp_dir("replace-nobackup");
        let empty = exp_file(&app, &dir, "empty.json");
        let cat = app.db.categories().unwrap()[0].id;
        let title = app.db.ensure_title(cat, "Survivor").unwrap();
        app.db.insert_entry(app.today(), title, 3.0, None).unwrap();
        // A file where the data directory should be makes the backup fail.
        app.db_path = empty.join("db.sqlite");
        let file = crate::export::load(&empty).unwrap();
        let mode = crate::db::ImportMode::Replace;
        let run = crate::export::dry_run(&app.db, &app.config, &file, mode).unwrap();
        assert!(crate::export::apply(&mut app, &file, &run).is_err());
        assert_eq!(app.db.entry_count().unwrap(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn optional_frames_load_lazily_and_miss_gracefully() {
        let dir = std::env::temp_dir().join(format!("ct-frames-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("nova")).unwrap();
        image::RgbaImage::from_pixel(2, 2, image::Rgba([0, 255, 0, 255]))
            .save(dir.join("nova/happy_blink.png"))
            .unwrap();
        let ctx = egui::Context::default();
        let mut sprites = Sprites::with_roots(vec![dir.clone()], "nova");
        let blink = wait_sprite(&mut sprites, &ctx, Mood::Happy, Frame::Blink);
        assert!(matches!(blink, Sprite::Ready(_)));
        // Absent art resolves without a trip through a decode thread.
        assert!(matches!(
            sprites.get_frame(&ctx, Mood::Happy, Frame::Talk),
            Sprite::Missing
        ));
        assert!(matches!(
            sprites.get_frame(&ctx, Mood::Happy, Frame::Normal),
            Sprite::Missing
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn undo_restores_once_then_reports_nothing_to_restore() {
        let mut app = test_app("undo-once");
        let cat = app.db.categories().unwrap()[0].id;
        let title = app.db.ensure_title(cat, "Undo once").unwrap();
        let id = app.db.insert_entry(app.today(), title, 2.0, None).unwrap();
        app.refresh().unwrap();
        app.delete_entry(id);
        assert_eq!(app.entry_count, 0);
        let pending = app.last_delete.clone().expect("delete records undo");

        app.apply_undo(Undo::RestoreEntry(pending.clone()));
        assert_eq!(app.entry_count, 1);
        assert!(app.last_delete.is_none());

        app.apply_undo(Undo::RestoreEntry(pending));
        assert_eq!(app.entry_count, 1);
        assert!(app.toasts.iter().any(|t| t.message == "Nothing to restore"));
    }

    #[test]
    fn day_rollover_refreshes_today() {
        let mut app = test_app("rollover");
        let cat = app.db.categories().unwrap()[0].id;
        let title = app.db.ensure_title(cat, "Rollover").unwrap();
        let today = app.today();
        app.db.insert_entry(today, title, 2.0, None).unwrap();
        app.refresh().unwrap();
        assert_eq!(app.today_entries.len(), 1);
        let tomorrow = today + chrono::Duration::days(1);
        app.check_day_rollover(tomorrow);
        assert_eq!(app.current_day, tomorrow);
        assert!(app.today_entries.is_empty());
        assert!((app.today_score).abs() < 1e-9);
        assert!(app.stats_cache.is_none());
        assert!(app.day_detail.is_none());
    }

    #[test]
    fn settings_drag_commits_once() {
        let mut app = test_app("drag-count");
        let cat = app.db.categories().unwrap()[0].id;
        let mut draft = crate::ui::settings::CategoryDraft {
            id: cat,
            name: "Study".into(),
            color: "#A78BFA".into(),
            icon: "▤".into(),
            weight: 1.0,
            cap: 2.0,
            has_cap: false,
        };
        crate::db::reset_db_update_count();
        for weight in [0.2, 0.4, 0.6, 0.8, 1.2, 1.5] {
            draft.weight = weight;
            assert_eq!(crate::db::db_update_count(), 0, "drag tick wrote to the DB");
        }
        crate::ui::settings::write_draft(&mut app, &draft);
        assert_eq!(
            crate::db::db_update_count(),
            1,
            "drag end must write exactly once"
        );
        assert!((app.db.category(cat).unwrap().unwrap().weight - 1.5).abs() < 1e-9);
    }

    #[test]
    fn settings_changes_recompute_scores_and_invalidate_cache() {
        let mut app = test_app("settings-recompute");
        let cat = app.db.categories().unwrap()[0].id;
        let title = app.db.ensure_title(cat, "Settings input").unwrap();
        app.db.insert_entry(app.today(), title, 4.0, None).unwrap();
        app.refresh().unwrap();
        app.ensure_stats();
        assert!(app.stats_cache.is_some());
        assert!((app.today_score - 100.0).abs() < 1e-9);

        let mut draft = crate::ui::settings::CategoryDraft {
            id: cat,
            name: "Study".into(),
            color: "#A78BFA".into(),
            icon: "▤".into(),
            weight: 0.5,
            cap: 2.0,
            has_cap: false,
        };
        crate::ui::settings::write_draft(&mut app, &draft);
        assert!((app.today_score - 50.0).abs() < 1e-9, "weight not applied");
        assert!(app.stats_cache.is_none(), "weight did not invalidate stats");

        draft.has_cap = true;
        draft.cap = 1.0;
        draft.weight = 1.0;
        crate::ui::settings::write_draft(&mut app, &draft);
        assert!((app.today_score - 25.0).abs() < 1e-9, "cap not applied");

        app.ensure_stats();
        app.config.daily_target_hours = 8.0;
        let ctx = egui::Context::default();
        crate::ui::settings::commit_config(&mut app, &ctx, true);
        assert!((app.today_score - 12.5).abs() < 1e-9, "target not applied");
        assert!(app.stats_cache.is_none(), "target did not invalidate stats");
    }

    #[test]
    fn library_rename_conflict_offers_merge() {
        let mut app = test_app("rename-conflict");
        let cat = app.db.categories().unwrap()[0].id;
        let a = app.db.ensure_title(cat, "Alpha").unwrap();
        let b = app.db.ensure_title(cat, "Beta").unwrap();
        let err = crate::ui::library::rename_title(&mut app, a, "beta").unwrap_err();
        assert!(err.contains("already exists"), "{err}");
        assert_eq!(app.library.merge, Some((a, b)));
        assert_eq!(app.db.title(a).unwrap().unwrap().name, "Alpha");
        assert!(app
            .toasts
            .iter()
            .any(|t| t.message.contains("merge instead")));
    }

    #[test]
    fn library_merge_rejects_cross_category() {
        let mut app = test_app("merge-cross");
        let cats = app.db.categories().unwrap();
        let a = app.db.ensure_title(cats[0].id, "Same name").unwrap();
        let b = app.db.ensure_title(cats[1].id, "Same name").unwrap();
        app.db.insert_entry(app.today(), a, 1.0, None).unwrap();
        crate::ui::library::merge_into(&mut app, a, b);
        assert!(app.db.title(a).unwrap().is_some());
        assert!(app.db.title(b).unwrap().is_some());
        assert_eq!(app.db.entries_for_title(a).unwrap().len(), 1);
        assert!(app
            .toasts
            .iter()
            .any(|t| t.message.contains("same category")));
    }

    #[test]
    fn archived_title_hides_from_quick_add_but_still_scores() {
        let mut app = test_app("archive-score");
        let cat = app.db.categories().unwrap()[3].id;
        let t = app.db.ensure_title(cat, "Archived work").unwrap();
        app.db.insert_entry(app.today(), t, 4.0, None).unwrap();
        app.refresh().unwrap();
        app.quick_add.category_idx = app.categories.iter().position(|c| c.id == cat).unwrap();
        app.refresh_title_suggestions();
        let before = app.today_score;
        assert!(before > 0.0);
        assert!(app.quick_add_titles().iter().any(|s| s == "Archived work"));

        let mut c = app.db.category(cat).unwrap().unwrap();
        c.archived = true;
        app.db.update_category(&c).unwrap();
        app.refresh().unwrap();
        assert!(!app.quick_add_titles().iter().any(|s| s == "Archived work"));
        assert!((app.today_score - before).abs() < 1e-9);
    }

    #[test]
    fn apply_theme_rebuilds_palette_and_style() {
        let mut app = test_app("theme");
        app.config.accent = "#FF0000".into();
        app.config.ui_scale = 1.5;
        app.config.text_scale = 1.2;
        app.config.density = crate::config::Density::Spacious;
        app.config.card_radius = 14.0;
        let ctx = egui::Context::default();
        app.apply_theme(&ctx);
        assert_eq!(app.palette.accent, egui::Color32::RED);
        assert_ne!(app.palette.bg, crate::theme::hex("#15101D"));
        assert!(app.palette.bg.r() > crate::theme::hex("#15101D").r());
        assert_eq!(app.palette.card_radius, 14.0);
        assert_eq!(app.palette.control_radius, 8.0);
        assert_eq!(
            ctx.global_style().visuals.hyperlink_color,
            egui::Color32::RED
        );
        // Spacing follows density only; ui_scale no longer scales the style.
        assert!((ctx.global_style().spacing.item_spacing.x - 10.0).abs() < 1e-6);
        let st = ctx.global_style();
        let body = &st.text_styles[&egui::TextStyle::Body];
        assert!((body.size - 16.8).abs() < 1e-4, "body size {body:?}");
        // set_zoom_factor lands at the start of the next pass.
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        assert!((ctx.zoom_factor() - 1.5).abs() < 1e-6);
    }

    #[test]
    fn sync_zoom_factor_adopts_keyboard_zoom() {
        let mut app = test_app("zoom-sync");
        let ctx = egui::Context::default();
        ctx.set_zoom_factor(1.3);
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        assert!((ctx.zoom_factor() - 1.3).abs() < 1e-6);
        assert_eq!(app.config.ui_scale, 1.0);
        app.sync_zoom_factor(&ctx);
        assert!((app.config.ui_scale - 1.3).abs() < 1e-6);
        let saved = crate::config::Config::load(&app.config_path).unwrap();
        assert!((saved.ui_scale - 1.3).abs() < 1e-6);
    }

    #[test]
    fn draw_path_runs_zero_sql() {
        let mut app = test_app("no-sql");
        let cat = app.db.categories().unwrap()[0].id;
        let title = app.db.ensure_title(cat, "Draw test").unwrap();
        let today = app.today();
        for days_ago in 0..30 {
            app.db
                .insert_entry(today - chrono::Duration::days(days_ago), title, 2.0, None)
                .unwrap();
        }
        app.refresh().unwrap();
        app.ensure_stats();

        let ctx = egui::Context::default();
        ctx.input_mut(|i| i.max_texture_side = 4096);
        app.select_day(Some(today));
        crate::db::reset_query_count();
        fn input() -> egui::RawInput {
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(960.0, 640.0),
                )),
                ..Default::default()
            }
        }
        ctx.run_ui(input(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui::today::show(&mut app, ui);
            });
        })
        .textures_delta
        .clear();
        ctx.run_ui(input(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui::stats::show(&mut app, ui);
            });
        })
        .textures_delta
        .clear();
        ctx.run_ui(input(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui::library::show(&mut app, ui);
            });
        })
        .textures_delta
        .clear();
        ctx.run_ui(input(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui::settings::show(&mut app, ui);
            });
        })
        .textures_delta
        .clear();
        assert_eq!(crate::db::query_count(), 0, "draw path issued SQL");
    }

    fn exp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("ct-exp-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn exp_file(app: &App, dir: &std::path::Path, name: &str) -> std::path::PathBuf {
        let path = dir.join(name);
        crate::export::write_json(&app.db, &app.config, &path).unwrap();
        path
    }

    #[test]
    fn export_wipe_import_restores_scores_and_settings() {
        let mut app = test_app("roundtrip");
        let cat = app.db.categories().unwrap()[0].clone();
        let mut changed = cat.clone();
        changed.weight = 1.5;
        changed.daily_cap_h = Some(3.0);
        app.db.update_category(&changed).unwrap();
        app.config.daily_target_hours = 5.0;
        app.config.streak_threshold = 70.0;
        app.refresh().unwrap();
        let title = app.db.ensure_title(cat.id, "Round trip").unwrap();
        for day in 0..10 {
            app.db
                .insert_entry(app.today() - chrono::Duration::days(day), title, 2.5, None)
                .unwrap();
        }
        app.refresh().unwrap();
        let scores_before = app.day_scores.clone();
        let streak_before =
            crate::scoring::streak(&scores_before, app.today(), app.config.streak_threshold);
        let from = app.today() - chrono::Duration::days(30);
        let counts_before = app.db.counts_per_date(from, app.today()).unwrap();

        let dir = exp_dir("roundtrip");
        let path = exp_file(&app, &dir, "export.json");
        app.db.reset_all().unwrap();
        app.refresh().unwrap();
        assert_eq!(app.entry_count, 0);

        let file = crate::export::load(&path).unwrap();
        let run =
            crate::export::dry_run(&app.db, &app.config, &file, crate::db::ImportMode::Replace)
                .unwrap();
        crate::export::apply(&mut app, &file, &run).unwrap();

        assert_eq!(app.day_scores.len(), scores_before.len());
        for (a, b) in app.day_scores.iter().zip(&scores_before) {
            assert_eq!(a.date, b.date);
            assert!(
                (a.score - b.score).abs() < 1e-9,
                "{} != {}",
                a.score,
                b.score
            );
        }
        let streak_after =
            crate::scoring::streak(&app.day_scores, app.today(), app.config.streak_threshold);
        assert_eq!(streak_before, streak_after);
        assert_eq!(
            app.db.counts_per_date(from, app.today()).unwrap(),
            counts_before
        );
        let restored = app.db.category_by_name(&cat.name).unwrap().unwrap();
        assert!((restored.weight - 1.5).abs() < 1e-9);
        assert_eq!(restored.daily_cap_h, Some(3.0));
        assert!((app.config.daily_target_hours - 5.0).abs() < 1e-9);
        assert!((app.config.streak_threshold - 70.0).abs() < 1e-9);
    }

    #[test]
    fn merge_import_is_idempotent() {
        let mut app = test_app("dedup");
        let cat = app.db.categories().unwrap()[0].id;
        let title = app.db.ensure_title(cat, "Dedup").unwrap();
        app.db
            .insert_entry(app.today(), title, 2.0, Some("note"))
            .unwrap();
        let dir = exp_dir("dedup");
        let path = exp_file(&app, &dir, "export.json");
        let file = crate::export::load(&path).unwrap();

        let first =
            crate::export::dry_run(&app.db, &app.config, &file, crate::db::ImportMode::Merge)
                .unwrap();
        let applied = crate::export::apply(&mut app, &file, &first).unwrap();
        assert_eq!(applied, first.counts);
        let before = app.entry_count;
        let second =
            crate::export::dry_run(&app.db, &app.config, &file, crate::db::ImportMode::Merge)
                .unwrap();
        assert_eq!(second.counts.entries, 0);
        assert_eq!(second.counts.skipped_entries, file.entries.len());
        let applied2 = crate::export::apply(&mut app, &file, &second).unwrap();
        assert_eq!(applied2.entries, 0);
        assert_eq!(app.entry_count, before);
    }

    #[test]
    fn import_preserves_identical_twin_entries() {
        let mut app = test_app("twins");
        let cat = app.db.categories().unwrap()[0].id;
        let title = app.db.ensure_title(cat, "Twins").unwrap();
        app.db.insert_entry(app.today(), title, 1.0, None).unwrap();
        app.db.insert_entry(app.today(), title, 1.0, None).unwrap();
        let dir = exp_dir("twins");
        let path = exp_file(&app, &dir, "export.json");
        let file = crate::export::load(&path).unwrap();
        assert_eq!(file.entries.len(), 2);

        let replace =
            crate::export::dry_run(&app.db, &app.config, &file, crate::db::ImportMode::Replace)
                .unwrap();
        assert_eq!(replace.counts.entries, 2);
        assert_eq!(replace.counts.skipped_entries, 0);
        let applied = crate::export::apply(&mut app, &file, &replace).unwrap();
        assert_eq!(applied, replace.counts);
        assert_eq!(app.entry_count, 2);

        let mut target = test_app("twins-target");
        let merge = crate::export::dry_run(
            &target.db,
            &target.config,
            &file,
            crate::db::ImportMode::Merge,
        )
        .unwrap();
        assert_eq!(merge.counts.entries, 2);
        assert_eq!(merge.counts.skipped_entries, 0);
        crate::export::apply(&mut target, &file, &merge).unwrap();
        assert_eq!(target.entry_count, 2);

        let again = crate::export::dry_run(
            &target.db,
            &target.config,
            &file,
            crate::db::ImportMode::Merge,
        )
        .unwrap();
        assert_eq!(again.counts.entries, 0);
        assert_eq!(again.counts.skipped_entries, 2);
    }

    #[test]
    fn replace_import_rolls_back_on_failure() {
        let mut app = test_app("rollback");
        let cat = app.db.categories().unwrap()[0].id;
        let title = app.db.ensure_title(cat, "Rollback").unwrap();
        app.db.insert_entry(app.today(), title, 2.0, None).unwrap();
        let before_cats = app.db.categories().unwrap().len();
        let before_titles = app.db.titles(cat).unwrap().len();
        let dir = exp_dir("rollback");
        let path = exp_file(&app, &dir, "export.json");
        let file = crate::export::load(&path).unwrap();
        let run =
            crate::export::dry_run(&app.db, &app.config, &file, crate::db::ImportMode::Replace)
                .unwrap();

        crate::db::FAIL_IMPORT.with(|c| c.set(true));
        assert!(crate::export::apply(&mut app, &file, &run).is_err());
        assert_eq!(app.db.entry_count().unwrap(), 1);
        assert_eq!(app.db.categories().unwrap().len(), before_cats);
        assert_eq!(app.db.titles(cat).unwrap().len(), before_titles);
        assert!(!crate::db::FAIL_IMPORT.with(|c| c.get()));
    }

    #[test]
    fn invalid_exports_leave_db_untouched() {
        let app = test_app("invalid");
        let cat = app.db.categories().unwrap()[0].id;
        let title = app.db.ensure_title(cat, "Invalid").unwrap();
        app.db.insert_entry(app.today(), title, 2.0, None).unwrap();
        let dir = exp_dir("invalid");
        let path = exp_file(&app, &dir, "base.json");
        let base: crate::export::ExportFile =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let before = app.db.entry_count().unwrap();

        let malformed = dir.join("malformed.json");
        std::fs::write(&malformed, "{ not json").unwrap();
        assert!(crate::export::load(&malformed).is_err());

        enum Bad {
            Format,
            Schema,
            Hours,
            Weight,
            Date,
            Name,
        }
        for kind in [
            Bad::Format,
            Bad::Schema,
            Bad::Hours,
            Bad::Weight,
            Bad::Date,
            Bad::Name,
        ] {
            let name = match kind {
                Bad::Format => "format",
                Bad::Schema => "schema",
                Bad::Hours => "hours",
                Bad::Weight => "weight",
                Bad::Date => "date",
                Bad::Name => "name",
            };
            let mut bad = base.clone();
            match kind {
                Bad::Format => bad.format_version = 99,
                Bad::Schema => bad.schema_version = 99,
                Bad::Hours => bad.entries[0].hours = 25.0,
                Bad::Weight => bad.categories[0].weight = 3.0,
                Bad::Date => bad.entries[0].date = "not-a-date".into(),
                Bad::Name => bad.categories[0].name.clear(),
            }
            let bad_path = dir.join(format!("{name}.json"));
            std::fs::write(&bad_path, serde_json::to_string(&bad).unwrap()).unwrap();
            assert!(
                crate::export::load(&bad_path).is_err(),
                "{name} was accepted"
            );
        }
        assert_eq!(app.db.entry_count().unwrap(), before);
    }

    #[test]
    fn import_rejects_bad_colour_without_writing() {
        let app = test_app("bad-colour");
        let cat = app.db.categories().unwrap()[0].id;
        let title = app.db.ensure_title(cat, "Colour").unwrap();
        app.db.insert_entry(app.today(), title, 1.0, None).unwrap();
        let dir = exp_dir("bad-colour");
        let path = exp_file(&app, &dir, "base.json");
        let mut file: crate::export::ExportFile =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        file.categories[0].color = "not-a-colour".to_string();
        let bad = dir.join("bad.json");
        std::fs::write(&bad, serde_json::to_string(&file).unwrap()).unwrap();
        let before = app.db.entry_count().unwrap();
        assert!(crate::export::load(&bad).is_err());
        assert_eq!(app.db.entry_count().unwrap(), before);
    }

    #[test]
    fn dry_run_counts_match_applied_import() {
        let mut app = test_app("dryrun");
        let cat = app.db.categories().unwrap()[0].id;
        let title = app.db.ensure_title(cat, "Preview title").unwrap();
        app.db.insert_entry(app.today(), title, 2.0, None).unwrap();
        let dir = exp_dir("dryrun");
        let path = exp_file(&app, &dir, "export.json");
        let file = crate::export::load(&path).unwrap();

        let mut target = test_app("dryrun-target");
        let merge = crate::export::dry_run(
            &target.db,
            &target.config,
            &file,
            crate::db::ImportMode::Merge,
        )
        .unwrap();
        assert!(merge.counts.titles > 0, "expected titles to be added");
        let applied = crate::export::apply(&mut target, &file, &merge).unwrap();
        assert_eq!(applied, merge.counts);

        let replace =
            crate::export::dry_run(&app.db, &app.config, &file, crate::db::ImportMode::Replace)
                .unwrap();
        assert_eq!(replace.counts.categories, file.categories.len());
        assert_eq!(replace.counts.titles, file.titles.len());
        assert_eq!(replace.counts.entries, file.entries.len());
        assert_eq!(replace.counts.skipped_entries, 0);
        assert_eq!(
            replace.replace_entries,
            app.db.entry_count().unwrap() as usize
        );
        let applied = crate::export::apply(&mut app, &file, &replace).unwrap();
        assert_eq!(applied, replace.counts);
    }

    #[test]
    fn reset_writes_backup_before_wiping() {
        let mut app = test_app("reset");
        let cat = app.db.categories().unwrap()[0].id;
        let title = app.db.ensure_title(cat, "Reset").unwrap();
        app.db.insert_entry(app.today(), title, 3.0, None).unwrap();
        let backup = crate::export::reset_with_backup(&mut app).unwrap();
        assert!(backup.exists(), "backup missing at {}", backup.display());
        let file = crate::export::load(&backup).unwrap();
        assert_eq!(file.entries.len(), 1);
        assert_eq!(app.db.entry_count().unwrap(), 0);
        assert!(
            !app.db.categories().unwrap().is_empty(),
            "defaults reseeded"
        );
        assert!(app.stats_cache.is_none());
        let _ = std::fs::remove_file(&backup);
    }

    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Shape};

    type Draw = fn(&mut App, &mut egui::Ui);
    type Texts = Vec<(String, Pos2)>;

    fn frame(ctx: &egui::Context, app: &mut App, events: Vec<Event>, draw: Draw) -> Texts {
        // 2400px mascot sprites exceed a bare Context's 2048 default; native
        // backends report the device limit instead.
        ctx.input_mut(|i| i.max_texture_side = 4096);
        fn walk(shape: &Shape, out: &mut Texts) {
            match shape {
                Shape::Text(t) => {
                    out.push((t.galley.text().to_string(), t.pos + t.galley.size() * 0.5))
                }
                Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(1200.0, 900.0),
            )),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |c| draw(app, c));
        output.textures_delta.clear();
        let mut texts = Vec::new();
        output
            .shapes
            .iter()
            .for_each(|s| walk(&s.shape, &mut texts));
        texts
    }

    fn settle(ctx: &egui::Context, app: &mut App, draw: Draw) -> Texts {
        frame(ctx, app, Vec::new(), draw);
        frame(ctx, app, Vec::new(), draw)
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn click(ctx: &egui::Context, app: &mut App, pos: Pos2, draw: Draw) {
        frame(ctx, app, vec![Event::PointerMoved(pos)], draw);
        frame(ctx, app, vec![button(pos, true)], draw);
        frame(ctx, app, vec![button(pos, false)], draw);
    }

    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    fn find(texts: &Texts, wanted: &str) -> Pos2 {
        texts
            .iter()
            .rev()
            .find(|(t, _)| t == wanted)
            .unwrap_or_else(|| panic!("'{wanted}' not painted: {texts:?}"))
            .1
    }

    fn draw_modal(app: &mut App, ui: &mut egui::Ui) {
        app.edit_modal(ui.ctx());
    }

    fn draw_library(app: &mut App, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| ui::library::show(app, ui));
    }

    fn draw_settings(app: &mut App, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| ui::settings::show(app, ui));
    }

    fn draw_today(app: &mut App, ui: &mut egui::Ui) {
        egui::CentralPanel::default().show(ui, |ui| ui::today::show(app, ui));
    }

    fn categories_app(name: &str) -> App {
        let mut app = test_app(name);
        app.screen = Screen::Settings;
        app.settings.tab = crate::ui::settings::SettingsTab::Categories;
        app
    }

    fn logged(app: &mut App, title: &str) {
        app.quick_add.title = title.into();
        assert!(app.submit_quick_add());
    }

    #[test]
    fn ui_edit_modal_saves_changed_hours() {
        let mut app = test_app("ui-edit");
        logged(&mut app, "Edit");
        let id = app.today_entries[0].id;
        app.begin_edit(id);
        let ctx = egui::Context::default();
        let texts = settle(&ctx, &mut app, draw_modal);
        click(&ctx, &mut app, find(&texts, "+"), draw_modal);
        let texts = settle(&ctx, &mut app, draw_modal);
        click(&ctx, &mut app, find(&texts, "Save"), draw_modal);
        assert!((app.db.entry(id).unwrap().unwrap().hours - 1.25).abs() < 1e-9);
        assert!(app.editing.is_none());
    }

    #[test]
    fn ui_library_rename_keeps_typed_text() {
        let mut app = test_app("ui-rename");
        logged(&mut app, "Old");
        let id = app.today_entries[0].title_id;
        app.library.rename = Some((id, "Old".into()));
        let ctx = egui::Context::default();
        let texts = settle(&ctx, &mut app, draw_library);
        click(&ctx, &mut app, find(&texts, "Old"), draw_library);
        frame(&ctx, &mut app, vec![Event::Text("ZZ".into())], draw_library);
        let texts = settle(&ctx, &mut app, draw_library);
        click(&ctx, &mut app, find(&texts, "Rename"), draw_library);
        let name = app.db.title(id).unwrap().unwrap().name;
        assert!(name.contains("ZZ"), "{name}");
    }

    #[test]
    fn ui_category_icon_persists() {
        let mut app = categories_app("ui-icon");
        let cat = app.all_categories[0].clone();
        let ctx = egui::Context::default();
        let texts = settle(&ctx, &mut app, draw_settings);
        click(&ctx, &mut app, find(&texts, &cat.icon), draw_settings);
        frame(&ctx, &mut app, vec![Event::Text("Q".into())], draw_settings);
        let texts = settle(&ctx, &mut app, draw_settings);
        click(&ctx, &mut app, find(&texts, "Categories"), draw_settings);
        settle(&ctx, &mut app, draw_settings);
        let icon = app.db.category(cat.id).unwrap().unwrap().icon;
        assert!(icon.contains('Q'), "{icon}");
    }

    #[test]
    fn ui_category_cap_drag_persists() {
        let mut app = categories_app("ui-cap");
        let id = app.all_categories[0].id;
        let ctx = egui::Context::default();
        let texts = settle(&ctx, &mut app, draw_settings);
        let checkbox = texts.iter().find(|(t, _)| t == "Daily cap").unwrap().1;
        click(&ctx, &mut app, checkbox, draw_settings);
        let texts = settle(&ctx, &mut app, draw_settings);
        let from = texts.iter().find(|(t, _)| t.ends_with(" h")).unwrap().1;
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerMoved(from)],
            draw_settings,
        );
        frame(&ctx, &mut app, vec![button(from, true)], draw_settings);
        let mut to = from;
        for _ in 0..6 {
            to.x += 10.0;
            frame(&ctx, &mut app, vec![Event::PointerMoved(to)], draw_settings);
        }
        frame(&ctx, &mut app, vec![button(to, false)], draw_settings);
        settle(&ctx, &mut app, draw_settings);
        let cap = app.db.category(id).unwrap().unwrap().daily_cap_h.unwrap();
        assert!(cap > 2.0, "{cap}");
    }

    #[test]
    fn ui_category_colour_change_commits() {
        let mut app = categories_app("ui-colour");
        let id = app.all_categories[0].id;
        let ctx = egui::Context::default();
        settle(&ctx, &mut app, draw_settings);
        app.settings.drafts[0].color = "#FF0000".into();
        settle(&ctx, &mut app, draw_settings);
        assert_eq!(app.db.category(id).unwrap().unwrap().color, "#FF0000");
    }

    #[test]
    fn ui_escape_cancels_category_rename() {
        let mut app = categories_app("ui-escape");
        let cat = app.all_categories[0].clone();
        app.settings.rename = Some((cat.id, "Typed".into()));
        let ctx = egui::Context::default();
        let texts = settle(&ctx, &mut app, draw_settings);
        click(&ctx, &mut app, find(&texts, "Typed"), draw_settings);
        frame(&ctx, &mut app, vec![key(Key::Escape)], draw_settings);
        settle(&ctx, &mut app, draw_settings);
        assert_eq!(app.db.category(cat.id).unwrap().unwrap().name, cat.name);
        assert!(app.settings.rename.is_none());
    }

    #[test]
    fn ui_title_suggestion_is_clickable() {
        let mut app = test_app("ui-suggest");
        logged(&mut app, "Algebra");
        app.quick_add.title = "Alg".into();
        app.today_entries.clear();
        app.toasts.clear();
        let ctx = egui::Context::default();
        settle(&ctx, &mut app, draw_today);
        let texts = settle(&ctx, &mut app, draw_today);
        click(&ctx, &mut app, find(&texts, "Algebra"), draw_today);
        assert_eq!(app.quick_add.title, "Algebra");
    }

    #[test]
    fn write_draft_never_stores_unimportable_values() {
        let mut app = test_app("draft-guard");
        let cat = app.all_categories[0].clone();
        let draft = crate::ui::settings::CategoryDraft {
            id: cat.id,
            name: cat.name,
            color: cat.color,
            icon: "  ".into(),
            weight: 1.0,
            cap: 0.0,
            has_cap: true,
        };
        crate::ui::settings::write_draft(&mut app, &draft);
        let stored = app.db.category(cat.id).unwrap().unwrap();
        assert_eq!(stored.icon, "•");
        assert_eq!(stored.daily_cap_h, Some(0.25));
    }

    #[test]
    fn undo_survives_a_reused_id_and_never_duplicates() {
        let mut app = test_app("undo-reuse");
        logged(&mut app, "first");
        app.delete_entry(app.today_entries[0].id);
        logged(&mut app, "second");
        let deleted = app.last_delete.clone().unwrap();
        app.apply_undo(Undo::RestoreEntry(deleted.clone()));
        assert_eq!(app.entry_count, 2);
        app.apply_undo(Undo::RestoreEntry(deleted));
        assert_eq!(app.entry_count, 2);
    }

    #[test]
    fn idle_line_is_spoken_once_per_quiet_stretch() {
        let mut app = test_app("idle-line");
        app.dialogue = DialoguePicker::from_toml(default_dialogues()).unwrap();
        app.bubble = None;
        app.maybe_speak_idle(true);
        assert!(app.bubble.is_none(), "too early");
        let Some(past) = Instant::now().checked_sub(IDLE_AFTER) else {
            return; // the monotonic clock is younger than the idle window
        };
        app.last_log = past;
        app.maybe_speak_idle(true);
        assert!(app.bubble.as_ref().is_some_and(|b| !b.persistent));
        app.bubble = None;
        app.maybe_speak_idle(true);
        assert!(app.bubble.is_none(), "repeated");
    }
}
