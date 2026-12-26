use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{bail, Context, Result};
use chrono::{Local, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::db::{
    self, Db, ImportCategory, ImportCounts, ImportEntry, ImportMode, ImportPayload, ImportTitle,
};
use crate::model::TitleStatus;

pub const FORMAT_VERSION: u32 = 1;
pub const MAX_FILE_BYTES: u64 = 50 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportCategory {
    pub name: String,
    pub weight: f64,
    pub daily_cap_h: Option<f64>,
    pub color: String,
    pub icon: String,
    pub archived: bool,
    pub sort_order: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportTitle {
    pub category_name: String,
    pub name: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportEntry {
    pub date: String,
    pub category_name: String,
    pub title_name: String,
    pub hours: f64,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportFile {
    pub format_version: u32,
    pub schema_version: i64,
    pub daily_target_hours: f64,
    pub streak_threshold: f64,
    pub categories: Vec<ExportCategory>,
    pub titles: Vec<ExportTitle>,
    pub entries: Vec<ExportEntry>,
}

pub fn data_dir() -> Result<PathBuf> {
    Ok(db::default_db_path()?
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf())
}

pub fn app_data_dir(app: &App) -> PathBuf {
    app.db_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}

pub fn default_export_path() -> Result<PathBuf> {
    Ok(data_dir()?.join("exports").join(format!(
        "chaostracer-{}.json",
        Local::now().format("%Y%m%d")
    )))
}

pub fn csv_path_for(path: &Path) -> PathBuf {
    path.with_extension("csv")
}

/// Replaces `path` in one step: readers see the old file or the new one, never
/// a partial write. Follows symlinks and keeps the permissions of an existing file.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let dir = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir)
        .with_context(|| format!("create export directory {}", dir.display()))?;
    let tmp = dir.join(format!(
        ".chaostracer-{}-{}.tmp",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .with_context(|| format!("write {}", tmp.display()))?;
    let written = (|| -> std::io::Result<()> {
        if let Ok(meta) = std::fs::metadata(&target) {
            if meta.is_file() {
                file.set_permissions(meta.permissions())?;
            }
        }
        file.write_all(bytes)?;
        file.sync_all()?;
        std::fs::rename(&tmp, &target)
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e).with_context(|| format!("write {}", path.display()));
    }
    #[cfg(unix)]
    if let Ok(dir) = std::fs::File::open(dir) {
        let _ = dir.sync_all();
    }
    Ok(())
}

fn build_file(db: &Db, config: &crate::config::Config) -> Result<ExportFile> {
    let categories = db
        .categories()?
        .into_iter()
        .map(|c| ExportCategory {
            name: c.name,
            weight: c.weight,
            daily_cap_h: c.daily_cap_h,
            color: c.color,
            icon: c.icon,
            archived: c.archived,
            sort_order: c.sort_order,
        })
        .collect();
    let mut titles = Vec::new();
    for c in db.categories()? {
        for t in db.titles(c.id)? {
            titles.push(ExportTitle {
                category_name: c.name.clone(),
                name: t.name,
                status: t.status.as_str().to_string(),
            });
        }
    }
    let entries = db
        .all_entry_rows()?
        .into_iter()
        .map(|e| ExportEntry {
            date: e.date.format("%Y-%m-%d").to_string(),
            category_name: e.category_name,
            title_name: e.title_name,
            hours: e.hours,
            note: e.note,
        })
        .collect();
    Ok(ExportFile {
        format_version: FORMAT_VERSION,
        schema_version: db.schema_version()?,
        daily_target_hours: config.daily_target_hours,
        streak_threshold: config.streak_threshold,
        categories,
        titles,
        entries,
    })
}

pub fn write_json(db: &Db, config: &crate::config::Config, path: &Path) -> Result<usize> {
    let file = build_file(db, config)?;
    let text = serde_json::to_string_pretty(&file).context("serialize export")?;
    write_atomic(path, text.as_bytes())?;
    Ok(file.entries.len())
}

pub fn csv_cell(value: &str) -> String {
    let first = value.chars().next();
    let guarded = if first.is_some_and(|c| matches!(c, '=' | '+' | '-' | '@')) {
        format!("'{value}")
    } else {
        value.to_string()
    };
    if guarded.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

fn hours_cell(hours: f64) -> String {
    if (hours - hours.round()).abs() < 1e-9 {
        format!("{}", hours.round() as i64)
    } else {
        format!("{hours}")
    }
}

pub fn write_csv(db: &Db, path: &Path) -> Result<usize> {
    let rows: Vec<crate::model::EntryRow> = db.all_entry_rows()?;
    let mut text = String::from("date,category,title,hours,note\n");
    for row in &rows {
        text.push_str(&format!(
            "{},{},{},{},{}\n",
            csv_cell(&row.date.format("%Y-%m-%d").to_string()),
            csv_cell(&row.category_name),
            csv_cell(&row.title_name),
            csv_cell(&hours_cell(row.hours)),
            csv_cell(row.note.as_deref().unwrap_or(""))
        ));
    }
    write_atomic(path, text.as_bytes())?;
    Ok(rows.len())
}

pub fn load(path: &Path) -> Result<ExportFile> {
    let meta = std::fs::metadata(path).with_context(|| format!("read {}", path.display()))?;
    if meta.len() > MAX_FILE_BYTES {
        bail!("export file is larger than 50 MB");
    }
    let text = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    let file: ExportFile = serde_json::from_str(&text).context("invalid export JSON")?;
    validate(&file)?;
    Ok(file)
}

pub fn validate(file: &ExportFile) -> Result<()> {
    if file.format_version == 0 || file.format_version > FORMAT_VERSION {
        bail!(
            "unsupported format version {} (supported: {})",
            file.format_version,
            FORMAT_VERSION
        );
    }
    if file.schema_version <= 0 || file.schema_version > db::SCHEMA_VERSION {
        bail!(
            "unsupported schema version {} (supported: {})",
            file.schema_version,
            db::SCHEMA_VERSION
        );
    }
    if !file.daily_target_hours.is_finite() || file.daily_target_hours <= 0.0 {
        bail!("daily target must be a positive finite number");
    }
    if !file.streak_threshold.is_finite() || !(0.0..=100.0).contains(&file.streak_threshold) {
        bail!("streak threshold must be within 0..=100");
    }
    let mut categories = HashSet::new();
    for c in &file.categories {
        if c.name.trim().is_empty() {
            bail!("category name must not be empty");
        }
        if !categories.insert(c.name.trim().to_lowercase()) {
            bail!("duplicate category name '{}'", c.name);
        }
        if !c.weight.is_finite() || !(0.0..=2.0).contains(&c.weight) {
            bail!("category '{}' weight must be within 0..=2", c.name);
        }
        if let Some(cap) = c.daily_cap_h {
            if !cap.is_finite() || cap <= 0.0 || cap > 24.0 {
                bail!("category '{}' cap must be within (0, 24]", c.name);
            }
        }
        if !crate::theme::is_valid_hex(c.color.trim()) {
            bail!("category '{}' has an invalid colour", c.name);
        }
        if c.icon.trim().is_empty()
            || c.icon.chars().count() > 4
            || c.icon.chars().any(char::is_control)
        {
            bail!("category '{}' has an invalid icon", c.name);
        }
    }
    let mut titles = HashSet::new();
    for t in &file.titles {
        if t.name.trim().is_empty() || t.category_name.trim().is_empty() {
            bail!("title and category names must not be empty");
        }
        let cat = t.category_name.trim().to_lowercase();
        if !categories.contains(&cat) {
            bail!(
                "title '{}' references unknown category '{}'",
                t.name,
                t.category_name
            );
        }
        if !titles.insert((cat, t.name.trim().to_lowercase())) {
            bail!("duplicate title '{}' in '{}'", t.name, t.category_name);
        }
    }
    for e in &file.entries {
        NaiveDate::parse_from_str(&e.date, "%Y-%m-%d")
            .with_context(|| format!("invalid date '{}'", e.date))?;
        if !e.hours.is_finite() || !(e.hours > 0.0 && e.hours <= 24.0) {
            bail!("entry hours must be in (0, 24]");
        }
        let key = (
            e.category_name.trim().to_lowercase(),
            e.title_name.trim().to_lowercase(),
        );
        if !titles.contains(&key) {
            bail!(
                "entry references unknown title '{}' in '{}'",
                e.title_name,
                e.category_name
            );
        }
    }
    Ok(())
}

pub fn payload(file: &ExportFile) -> ImportPayload {
    ImportPayload {
        categories: file
            .categories
            .iter()
            .map(|c| ImportCategory {
                name: c.name.trim().to_string(),
                weight: c.weight,
                daily_cap_h: c.daily_cap_h,
                color: c.color.clone(),
                icon: c.icon.clone(),
                archived: c.archived,
                sort_order: c.sort_order,
            })
            .collect(),
        titles: file
            .titles
            .iter()
            .map(|t| ImportTitle {
                category_name: t.category_name.trim().to_string(),
                name: t.name.trim().to_string(),
                status: TitleStatus::from_str(&t.status).as_str().to_string(),
            })
            .collect(),
        entries: file
            .entries
            .iter()
            .map(|e| ImportEntry {
                date: NaiveDate::parse_from_str(&e.date, "%Y-%m-%d").unwrap_or_default(),
                category_name: e.category_name.trim().to_string(),
                title_name: e.title_name.trim().to_string(),
                hours: e.hours,
                note: e.note.clone(),
            })
            .collect(),
    }
}

#[derive(Debug, Clone)]
pub struct DryRun {
    pub mode: ImportMode,
    pub counts: ImportCounts,
    pub replace_categories: usize,
    pub replace_titles: usize,
    pub replace_entries: usize,
    pub config_changes: Vec<String>,
}

pub fn dry_run(
    db: &Db,
    config: &crate::config::Config,
    file: &ExportFile,
    mode: ImportMode,
) -> Result<DryRun> {
    let mut counts = ImportCounts::default();
    let mut replace_categories = 0;
    let mut replace_titles = 0;
    let mut replace_entries = 0;
    if mode == ImportMode::Replace {
        replace_categories = db.categories()?.len();
        replace_titles = db
            .categories()?
            .iter()
            .try_fold(0usize, |acc, c| -> Result<usize> {
                Ok(acc + db.titles(c.id)?.len())
            })?;
        replace_entries = db.all_entry_rows()?.len();
        counts.categories = file.categories.len();
        counts.titles = file.titles.len();
        counts.entries = file.entries.len();
    } else {
        let mut existing_cats: HashSet<String> = db
            .categories()?
            .into_iter()
            .map(|c| c.name.to_lowercase())
            .collect();
        for c in &file.categories {
            if existing_cats.insert(c.name.trim().to_lowercase()) {
                counts.categories += 1;
            }
        }
        let mut existing_titles: HashSet<(String, String)> = HashSet::new();
        for c in db.categories()? {
            for t in db.titles(c.id)? {
                existing_titles.insert((c.name.to_lowercase(), t.name.to_lowercase()));
            }
        }
        for t in &file.titles {
            let key = (
                t.category_name.trim().to_lowercase(),
                t.name.trim().to_lowercase(),
            );
            if existing_titles.insert(key) {
                counts.titles += 1;
            }
        }
        let mut existing: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        for e in db.all_entry_rows()? {
            *existing
                .entry(db::entry_key(
                    e.date,
                    &e.category_name,
                    &e.title_name,
                    e.hours,
                    e.note.as_deref(),
                ))
                .or_insert(0) += 1;
        }
        for e in &file.entries {
            let key = db::entry_key(
                NaiveDate::parse_from_str(&e.date, "%Y-%m-%d")?,
                &e.category_name,
                &e.title_name,
                e.hours,
                e.note.as_deref(),
            );
            match existing.get_mut(&key) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    counts.skipped_entries += 1;
                }
                _ => counts.entries += 1,
            }
        }
    }
    let mut config_changes = Vec::new();
    if mode == ImportMode::Replace {
        if (config.daily_target_hours - file.daily_target_hours).abs() > 1e-9 {
            config_changes.push(format!(
                "daily target {:.2} → {:.2}",
                config.daily_target_hours, file.daily_target_hours
            ));
        }
        if (config.streak_threshold - file.streak_threshold).abs() > 1e-9 {
            config_changes.push(format!(
                "streak threshold {:.0} → {:.0}",
                config.streak_threshold, file.streak_threshold
            ));
        }
    }
    Ok(DryRun {
        mode,
        counts,
        replace_categories,
        replace_titles,
        replace_entries,
        config_changes,
    })
}

fn after_change(app: &mut App) {
    if let Err(e) = app.refresh() {
        app.push_error(format!("Refresh failed: {e}"));
    }
    crate::ui::settings::resync(app);
    app.day_detail = None;
    app.day_detail_entries.clear();
    app.stats_cache = None;
    app.recompute_mood(false);
}

/// Applies an import. Replace mode writes a backup first and changes nothing if
/// that fails.
pub fn apply(app: &mut App, file: &ExportFile, run: &DryRun) -> Result<ImportCounts> {
    let backup = match run.mode {
        ImportMode::Replace => Some(write_backup(app).context("backup before replace")?),
        ImportMode::Merge => None,
    };
    let counts = app.db.apply_import(&payload(file), run.mode)?;
    if run.mode == ImportMode::Replace {
        app.config.daily_target_hours = file.daily_target_hours;
        app.config.streak_threshold = file.streak_threshold;
        app.config.sanitize();
        app.save_config();
    }
    after_change(app);
    if let Some(backup) = backup {
        app.push_toast(format!("Backup at {}", backup.display()));
    }
    Ok(counts)
}

pub fn backup_path(dir: &Path, now: chrono::DateTime<Local>) -> PathBuf {
    dir.join(format!(
        "chaostracer-backup-{}.json",
        now.format("%Y%m%d-%H%M%S")
    ))
}

/// Claims an unused backup name, so two backups made within the same second
/// never overwrite each other.
fn reserve_backup(dir: &Path, now: chrono::DateTime<Local>) -> Result<PathBuf> {
    let first = backup_path(dir, now);
    let stem = first.with_extension("");
    for n in 0..1000 {
        let path = if n == 0 {
            first.clone()
        } else {
            PathBuf::from(format!("{}-{n}.json", stem.display()))
        };
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).with_context(|| format!("create {}", path.display())),
        }
    }
    bail!("no free backup name in {}", dir.display())
}

fn write_backup(app: &App) -> Result<PathBuf> {
    let dir = app_data_dir(app);
    std::fs::create_dir_all(&dir).with_context(|| format!("create {}", dir.display()))?;
    let backup = reserve_backup(&dir, Local::now())?;
    if let Err(e) = write_json(&app.db, &app.config, &backup) {
        let _ = std::fs::remove_file(&backup);
        return Err(e);
    }
    Ok(backup)
}

pub fn reset_with_backup(app: &mut App) -> Result<PathBuf> {
    let backup = write_backup(app)?;
    app.db.reset_all()?;
    after_change(app);
    app.push_toast(format!("Backup at {}", backup.display()));
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_names_include_time() {
        let dir = std::env::temp_dir().join(format!("ct-backup-name-{}", std::process::id()));
        let base = chrono::DateTime::from_timestamp(1_800_000_000, 0)
            .unwrap()
            .with_timezone(&Local);
        let first = backup_path(&dir, base);
        let second = backup_path(&dir, base + chrono::Duration::seconds(1));
        assert_eq!(
            first.file_name().unwrap().to_string_lossy(),
            format!("chaostracer-backup-{}.json", base.format("%Y%m%d-%H%M%S"))
        );
        assert_ne!(first, second, "same-day resets must not share a name");
    }

    #[test]
    fn csv_quoting_and_formula_guard() {
        assert_eq!(csv_cell("plain"), "plain");
        assert_eq!(csv_cell("a,b"), "\"a,b\"");
        assert_eq!(csv_cell("a\"b"), "\"a\"\"b\"");
        assert_eq!(csv_cell("a\nb"), "\"a\nb\"");
        for prefix in ["=", "+", "-", "@"] {
            assert_eq!(csv_cell(&format!("{prefix}cmd")), format!("'{prefix}cmd"));
        }
        assert_eq!(csv_cell("=a,b"), "\"'=a,b\"");
    }

    fn tmp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ct-write-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut out: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        out.sort();
        out
    }

    #[test]
    fn atomic_write_replaces_without_leftovers() {
        let dir = tmp_dir("replace");
        let path = dir.join("sub/out.json");
        write_atomic(&path, b"first, longer").unwrap();
        write_atomic(&path, b"second").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        assert_eq!(names(&dir.join("sub")), ["out.json"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_write_failure_cleans_up() {
        let dir = tmp_dir("fail");
        let path = dir.join("taken");
        std::fs::create_dir(&path).unwrap();
        assert!(write_atomic(&path, b"data").is_err());
        assert!(path.is_dir());
        assert_eq!(names(&dir), ["taken"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_keeps_symlinks_and_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tmp_dir("link");
        let real = dir.join("real.csv");
        let link = dir.join("link.csv");
        std::fs::write(&real, "old").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write_atomic(&link, b"new").unwrap();
        assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "new");
        let mode = std::fs::metadata(&real).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn backups_in_the_same_second_get_distinct_names() {
        let dir = tmp_dir("reserve");
        let now = Local::now();
        let first = reserve_backup(&dir, now).unwrap();
        let second = reserve_backup(&dir, now).unwrap();
        assert_eq!(first, backup_path(&dir, now));
        assert_ne!(first, second);
        assert_eq!(names(&dir).len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
