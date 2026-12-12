use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::NaiveDate;
use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::model::{
    Category, CategoryHours, DayScore, Entry, EntryRow, Title, TitleStatus, TitleWithStats,
};

pub const SCHEMA_VERSION: i64 = 1;

#[cfg(test)]
thread_local! {
    pub static QUERY_COUNT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    pub static UPDATE_COUNT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    pub static FAIL_IMPORT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub fn query_count() -> u64 {
    QUERY_COUNT.with(|c| c.get())
}

#[cfg(test)]
pub fn reset_query_count() {
    QUERY_COUNT.with(|c| c.set(0));
}

#[cfg(test)]
pub fn db_update_count() -> u64 {
    UPDATE_COUNT.with(|c| c.get())
}

#[cfg(test)]
pub fn reset_db_update_count() {
    UPDATE_COUNT.with(|c| c.set(0));
}

const MIGRATIONS: &[&str] = &[r#"
    CREATE TABLE categories (
      id            INTEGER PRIMARY KEY,
      name          TEXT NOT NULL UNIQUE,
      weight        REAL NOT NULL DEFAULT 1.0 CHECK (weight >= 0.0 AND weight <= 2.0),
      daily_cap_h   REAL,
      color         TEXT NOT NULL,
      icon          TEXT NOT NULL DEFAULT '•',
      archived      INTEGER NOT NULL DEFAULT 0,
      sort_order    INTEGER NOT NULL DEFAULT 0
    );

    CREATE TABLE titles (
      id            INTEGER PRIMARY KEY,
      category_id   INTEGER NOT NULL REFERENCES categories(id) ON DELETE CASCADE,
      name          TEXT NOT NULL,
      status        TEXT NOT NULL DEFAULT 'ongoing'
      CHECK (status IN ('ongoing', 'finished', 'dropped')),
      UNIQUE(category_id, name)
    );

    CREATE TABLE entries (
      id            INTEGER PRIMARY KEY,
      date          TEXT NOT NULL,
      title_id      INTEGER NOT NULL REFERENCES titles(id) ON DELETE CASCADE,
      hours         REAL NOT NULL CHECK (hours > 0 AND hours <= 24),
      note          TEXT,
      created_at    TEXT NOT NULL
    );
    CREATE INDEX idx_entries_date ON entries(date);

    "#];

const SEED_CATEGORIES: &[(&str, f64, Option<f64>, &str, &str)] = &[
    ("Study", 1.0, None, "#A78BFA", "▤"),
    ("Book", 0.9, None, "#4ADE80", "▥"),
    ("Series/Movie", 0.4, None, "#F472B6", "▷"),
    ("Game", 0.3, None, "#FBBF24", "▣"),
];

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("hours must be in (0, 24], got {0}")]
    InvalidHours(f64),
    #[error("name must not be empty")]
    EmptyName,
}

fn check_hours(hours: f64) -> Result<()> {
    if hours.is_finite() && hours > 0.0 && hours <= 24.0 {
        Ok(())
    } else {
        Err(DbError::InvalidHours(hours).into())
    }
}

fn check_name(name: &str) -> Result<()> {
    if name.trim().is_empty() {
        Err(DbError::EmptyName.into())
    } else {
        Ok(())
    }
}

pub(crate) fn parse_date(s: &str) -> rusqlite::Result<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::new(std::io::ErrorKind::InvalidData, e)),
        )
    })
}

fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339()
}

pub struct Db {
    raw: Connection,
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create data directory {}", parent.display()))?;
        }
        let conn = Connection::open(path)
            .with_context(|| format!("open database at {}", path.display()))?;
        configure(&conn)?;
        let mut db = Self { raw: conn };
        db.migrate()?;
        db.seed()?;
        Ok(db)
    }

    #[cfg(test)]
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        configure(&conn)?;
        let mut db = Self { raw: conn };
        db.migrate()?;
        db.seed()?;
        Ok(db)
    }

    pub fn conn(&self) -> &Connection {
        #[cfg(test)]
        QUERY_COUNT.with(|c| c.set(c.get() + 1));
        &self.raw
    }

    pub fn conn_mut(&mut self) -> &mut Connection {
        #[cfg(test)]
        QUERY_COUNT.with(|c| c.set(c.get() + 1));
        &mut self.raw
    }

    #[allow(dead_code)] // used by export
    pub fn schema_version(&self) -> Result<i64> {
        let v: Option<String> = self
            .conn()
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        match v {
            Some(s) => Ok(s.parse().unwrap_or(0)),
            None => Ok(0),
        }
    }

    fn migrate(&mut self) -> Result<()> {
        let tx = self.conn_mut().transaction()?;
        {
            let mut stmt = tx.prepare(
                "CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
            )?;
            stmt.execute([])?;
        }
        let current: i64 = tx
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);

        if current > SCHEMA_VERSION {
            anyhow::bail!(
                "database schema version {current} is newer than this build supports ({SCHEMA_VERSION})"
            );
        }
        for step in current..SCHEMA_VERSION {
            let sql = MIGRATIONS
                .get(step as usize)
                .with_context(|| format!("no migration step for version {step}"))?;
            tx.execute_batch(sql)
                .with_context(|| format!("migration {step} -> {}", step + 1))?;
            tx.execute(
                "INSERT INTO meta (key, value) VALUES ('schema_version', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![(step + 1).to_string()],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    fn seed(&mut self) -> Result<()> {
        let count: i64 = self
            .conn()
            .query_row("SELECT COUNT(*) FROM categories", [], |r| r.get(0))?;
        if count > 0 {
            return Ok(());
        }
        let tx = self.conn_mut().transaction()?;
        for (i, (name, weight, cap, color, icon)) in SEED_CATEGORIES.iter().enumerate() {
            tx.execute(
                "INSERT INTO categories (name, weight, daily_cap_h, color, icon, archived, sort_order)
                 VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
                params![name, weight, cap, color, icon, i as i64],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn meta_get(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn()
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn meta_set(&self, key: &str, value: &str) -> Result<()> {
        self.conn().execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn categories(&self) -> Result<Vec<Category>> {
        let mut stmt = self.conn().prepare(
            "SELECT id, name, weight, daily_cap_h, color, icon, archived, sort_order
             FROM categories ORDER BY archived, sort_order, name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], row_category)?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn active_categories(&self) -> Result<Vec<Category>> {
        Ok(self
            .categories()?
            .into_iter()
            .filter(|c| !c.archived)
            .collect())
    }
    pub fn category(&self, id: i64) -> Result<Option<Category>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT id, name, weight, daily_cap_h, color, icon, archived, sort_order
                 FROM categories WHERE id = ?1",
                [id],
                row_category,
            )
            .optional()?)
    }
    pub fn insert_category(&self, c: Category) -> Result<i64> {
        check_name(&c.name)?;
        self.conn().execute(
            "INSERT INTO categories (name, weight, daily_cap_h, color, icon, archived, sort_order)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                c.name.trim(),
                c.weight,
                c.daily_cap_h,
                c.color,
                c.icon,
                c.archived as i64,
                c.sort_order
            ],
        )?;
        Ok(self.conn().last_insert_rowid())
    }
    pub fn update_category(&self, c: &Category) -> Result<()> {
        check_name(&c.name)?;
        if let Some(other) = self.category_by_name(&c.name)? {
            if other.id != c.id {
                anyhow::bail!("category name '{}' already exists", c.name.trim());
            }
        }
        #[cfg(test)]
        UPDATE_COUNT.with(|c| c.set(c.get() + 1));
        let n = self.conn().execute(
            "UPDATE categories SET name = ?2, weight = ?3, daily_cap_h = ?4, color = ?5,
             icon = ?6, archived = ?7, sort_order = ?8 WHERE id = ?1",
            params![
                c.id,
                c.name.trim(),
                c.weight,
                c.daily_cap_h,
                c.color,
                c.icon,
                c.archived as i64,
                c.sort_order
            ],
        )?;
        ensure_rowcount(n, "update category")
    }
    pub fn delete_category(&self, id: i64) -> Result<()> {
        let n = self
            .conn()
            .execute("DELETE FROM categories WHERE id = ?1", [id])?;
        ensure_rowcount(n, "delete category")
    }

    pub fn category_by_name(&self, name: &str) -> Result<Option<Category>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT id, name, weight, daily_cap_h, color, icon, archived, sort_order
                 FROM categories WHERE name = ?1 COLLATE NOCASE",
                [name.trim()],
                row_category,
            )
            .optional()?)
    }

    pub fn swap_category_order(&self, a: i64, b: i64) -> Result<()> {
        let tx = self.conn().unchecked_transaction()?;
        let order_a: i64 = tx.query_row(
            "SELECT sort_order FROM categories WHERE id = ?1",
            [a],
            |r| r.get(0),
        )?;
        let order_b: i64 = tx.query_row(
            "SELECT sort_order FROM categories WHERE id = ?1",
            [b],
            |r| r.get(0),
        )?;
        tx.execute(
            "UPDATE categories SET sort_order = ?2 WHERE id = ?1",
            params![a, order_b],
        )?;
        tx.execute(
            "UPDATE categories SET sort_order = ?2 WHERE id = ?1",
            params![b, order_a],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn category_entry_count(&self, id: i64) -> Result<i64> {
        Ok(self.conn().query_row(
            "SELECT COUNT(e.id) FROM entries e
             JOIN titles t ON t.id = e.title_id
             WHERE t.category_id = ?1",
            [id],
            |r| r.get(0),
        )?)
    }

    pub fn title_by_name_in_category(&self, category_id: i64, name: &str) -> Result<Option<Title>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT id, category_id, name, status FROM titles
                 WHERE category_id = ?1 AND name = ?2 COLLATE NOCASE",
                params![category_id, name.trim()],
                row_title,
            )
            .optional()?)
    }

    pub fn entries_for_title(&self, title_id: i64) -> Result<Vec<Entry>> {
        let mut stmt = self.conn().prepare(
            "SELECT id, date, title_id, hours, note, created_at FROM entries
             WHERE title_id = ?1 ORDER BY date DESC, id DESC",
        )?;
        let rows = stmt.query_map([title_id], row_entry)?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn titles(&self, category_id: i64) -> Result<Vec<Title>> {
        let mut stmt = self.conn().prepare(
            "SELECT id, category_id, name, status FROM titles
             WHERE category_id = ?1 ORDER BY name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([category_id], row_title)?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn title(&self, id: i64) -> Result<Option<Title>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT id, category_id, name, status FROM titles WHERE id = ?1",
                [id],
                row_title,
            )
            .optional()?)
    }
    pub fn titles_with_stats(&self, category_id: i64) -> Result<Vec<TitleWithStats>> {
        let mut stmt = self.conn().prepare(
            "SELECT t.id, t.category_id, t.name, t.status,
                    COALESCE(SUM(e.hours), 0) AS total_hours,
                    MAX(e.date) AS last_logged,
                    COUNT(e.id) AS entry_count
             FROM titles t
             LEFT JOIN entries e ON e.title_id = t.id
             WHERE t.category_id = ?1
             GROUP BY t.id
             ORDER BY last_logged DESC, total_hours DESC, t.name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([category_id], |r| {
            let total_hours: f64 = r.get(4)?;
            let last_logged: Option<String> = r.get(5)?;
            let entry_count: i64 = r.get(6)?;
            Ok(TitleWithStats {
                title: Title {
                    id: r.get(0)?,
                    category_id: r.get(1)?,
                    name: r.get(2)?,
                    status: TitleStatus::from_str(&r.get::<_, String>(3)?),
                },
                total_hours,
                last_logged: last_logged.as_deref().map(parse_date).transpose()?,
                entry_count: entry_count.max(0) as u32,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn ensure_title(&self, category_id: i64, name: &str) -> Result<i64> {
        check_name(name)?;
        let name = name.trim();
        if let Some(id) = self
            .conn()
            .query_row(
                "SELECT id FROM titles WHERE category_id = ?1 AND name = ?2 COLLATE NOCASE",
                params![category_id, name],
                |r| r.get(0),
            )
            .optional()?
        {
            return Ok(id);
        }
        self.conn().execute(
            "INSERT INTO titles (category_id, name, status) VALUES (?1, ?2, 'ongoing')",
            params![category_id, name],
        )?;
        Ok(self.conn().last_insert_rowid())
    }
    pub fn rename_title(&self, id: i64, name: &str) -> Result<()> {
        check_name(name)?;
        let existing = self
            .title(id)?
            .ok_or_else(|| anyhow::anyhow!("rename title affected no rows"))?;
        if let Some(other) = self.title_by_name_in_category(existing.category_id, name)? {
            if other.id != id {
                anyhow::bail!(
                    "title name '{}' already exists in this category",
                    name.trim()
                );
            }
        }
        let n = self.conn().execute(
            "UPDATE titles SET name = ?2 WHERE id = ?1",
            params![id, name.trim()],
        )?;
        ensure_rowcount(n, "rename title")
    }
    pub fn set_title_status(&self, id: i64, status: TitleStatus) -> Result<()> {
        let n = self.conn().execute(
            "UPDATE titles SET status = ?2 WHERE id = ?1",
            params![id, status.as_str()],
        )?;
        ensure_rowcount(n, "set title status")
    }
    pub fn merge_titles(&self, from: i64, to: i64) -> Result<()> {
        if from == to {
            anyhow::bail!("cannot merge a title into itself");
        }
        // Rolls back on error.
        let tx = self.conn().unchecked_transaction()?;
        let cat_of = |id: i64| -> Result<Option<i64>> {
            Ok(tx
                .query_row("SELECT category_id FROM titles WHERE id = ?1", [id], |r| {
                    r.get::<_, i64>(0)
                })
                .optional()?)
        };
        let from_cat =
            cat_of(from)?.ok_or_else(|| anyhow::anyhow!("title {from} does not exist"))?;
        let to_cat = cat_of(to)?.ok_or_else(|| anyhow::anyhow!("title {to} does not exist"))?;
        if from_cat != to_cat {
            anyhow::bail!("titles are in different categories");
        }
        tx.execute(
            "UPDATE entries SET title_id = ?2 WHERE title_id = ?1",
            params![from, to],
        )?;
        tx.execute("DELETE FROM titles WHERE id = ?1", [from])?;
        tx.commit()?;
        Ok(())
    }
    pub fn delete_title(&self, id: i64) -> Result<()> {
        let n = self
            .conn()
            .execute("DELETE FROM titles WHERE id = ?1", [id])?;
        ensure_rowcount(n, "delete title")
    }

    pub fn insert_entry(
        &self,
        date: NaiveDate,
        title_id: i64,
        hours: f64,
        note: Option<&str>,
    ) -> Result<i64> {
        check_hours(hours)?;
        if self.title(title_id)?.is_none() {
            anyhow::bail!("title {title_id} does not exist");
        }
        self.conn().execute(
            "INSERT INTO entries (date, title_id, hours, note, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                date.format("%Y-%m-%d").to_string(),
                title_id,
                hours,
                note,
                now_rfc3339()
            ],
        )?;
        Ok(self.conn().last_insert_rowid())
    }

    pub fn add_entry_ensuring_title(
        &self,
        date: NaiveDate,
        category_id: i64,
        title_name: &str,
        hours: f64,
        note: Option<&str>,
    ) -> Result<i64> {
        check_hours(hours)?;
        check_name(title_name)?;
        let name = title_name.trim();
        let tx = self.conn().unchecked_transaction()?;
        let title_id = match tx
            .query_row(
                "SELECT id FROM titles WHERE category_id = ?1 AND name = ?2 COLLATE NOCASE",
                params![category_id, name],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
        {
            Some(id) => id,
            None => {
                tx.execute(
                    "INSERT INTO titles (category_id, name, status) VALUES (?1, ?2, 'ongoing')",
                    params![category_id, name],
                )?;
                tx.last_insert_rowid()
            }
        };
        tx.execute(
            "INSERT INTO entries (date, title_id, hours, note, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                date.format("%Y-%m-%d").to_string(),
                title_id,
                hours,
                note,
                now_rfc3339()
            ],
        )?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        Ok(id)
    }

    pub fn restore_entry(&self, e: &Entry) -> Result<()> {
        check_hours(e.hours)?;
        if self.title(e.title_id)?.is_none() {
            anyhow::bail!(
                "title {} no longer exists; cannot restore entry",
                e.title_id
            );
        }
        let restored: bool = self.conn().query_row(
            "SELECT EXISTS(SELECT 1 FROM entries WHERE created_at = ?1 AND title_id = ?2)",
            params![e.created_at, e.title_id],
            |r| r.get(0),
        )?;
        if restored {
            anyhow::bail!("entry is already restored");
        }
        // SQLite may have reused the id; a NULL id assigns a fresh one.
        self.conn().execute(
            "INSERT INTO entries (id, date, title_id, hours, note, created_at)
             VALUES (
                 CASE WHEN EXISTS(SELECT 1 FROM entries WHERE id = ?1) THEN NULL ELSE ?1 END,
                 ?2, ?3, ?4, ?5, ?6)",
            params![
                e.id,
                e.date.format("%Y-%m-%d").to_string(),
                e.title_id,
                e.hours,
                e.note,
                e.created_at
            ],
        )?;
        Ok(())
    }

    pub fn update_entry(&self, e: &Entry) -> Result<()> {
        check_hours(e.hours)?;
        let n = self.conn().execute(
            "UPDATE entries SET date = ?2, title_id = ?3, hours = ?4, note = ?5 WHERE id = ?1",
            params![
                e.id,
                e.date.format("%Y-%m-%d").to_string(),
                e.title_id,
                e.hours,
                e.note
            ],
        )?;
        ensure_rowcount(n, "update entry")
    }

    pub fn delete_entry(&self, id: i64) -> Result<()> {
        let n = self
            .conn()
            .execute("DELETE FROM entries WHERE id = ?1", [id])?;
        ensure_rowcount(n, "delete entry")
    }

    pub fn entry(&self, id: i64) -> Result<Option<Entry>> {
        Ok(self
            .conn()
            .query_row(
                "SELECT id, date, title_id, hours, note, created_at FROM entries WHERE id = ?1",
                [id],
                row_entry,
            )
            .optional()?)
    }

    pub fn entries_for_date(&self, date: NaiveDate) -> Result<Vec<Entry>> {
        let mut stmt = self.conn().prepare(
            "SELECT id, date, title_id, hours, note, created_at FROM entries
             WHERE date = ?1 ORDER BY created_at DESC, id DESC",
        )?;
        let rows = stmt.query_map([date.format("%Y-%m-%d").to_string()], row_entry)?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn entries_in_range(&self, from: NaiveDate, to: NaiveDate) -> Result<Vec<EntryRow>> {
        if from > to {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn().prepare(
            "SELECT e.id, e.date, e.hours, e.note, e.created_at,
                    t.id, t.name, t.status,
                    c.id, c.name, c.color, c.icon, c.weight, c.daily_cap_h
             FROM entries e
             JOIN titles t    ON t.id = e.title_id
             JOIN categories c ON c.id = t.category_id
             WHERE e.date >= ?1 AND e.date <= ?2
             ORDER BY e.date, e.created_at",
        )?;
        let rows = stmt.query_map(
            params![
                from.format("%Y-%m-%d").to_string(),
                to.format("%Y-%m-%d").to_string()
            ],
            row_entry_row,
        )?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn hours_per_category(&self, from: NaiveDate, to: NaiveDate) -> Result<Vec<CategoryHours>> {
        if from > to {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn().prepare(
            "SELECT c.id, c.name, c.weight, c.daily_cap_h, c.color, c.icon, c.archived,
                    c.sort_order, COALESCE(SUM(e.hours), 0) AS hours
             FROM categories c
             LEFT JOIN titles t  ON t.category_id = c.id
             LEFT JOIN entries e ON e.title_id = t.id
                              AND e.date >= ?1 AND e.date <= ?2
             GROUP BY c.id
             HAVING hours > 0
             ORDER BY c.archived, hours DESC, c.sort_order",
        )?;
        let rows = stmt.query_map(
            params![
                from.format("%Y-%m-%d").to_string(),
                to.format("%Y-%m-%d").to_string()
            ],
            |r| {
                let hours: f64 = r.get(8)?;
                Ok(CategoryHours {
                    category: Category {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        weight: r.get(2)?,
                        daily_cap_h: r.get(3)?,
                        color: r.get(4)?,
                        icon: r.get(5)?,
                        archived: r.get::<_, i64>(6)? != 0,
                        sort_order: r.get(7)?,
                    },
                    hours,
                })
            },
        )?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn counts_per_date(
        &self,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<std::collections::HashMap<NaiveDate, usize>> {
        let mut stmt = self.conn().prepare(
            "SELECT date, COUNT(*) FROM entries WHERE date >= ?1 AND date <= ?2 GROUP BY date",
        )?;
        let rows = stmt.query_map(
            params![
                from.format("%Y-%m-%d").to_string(),
                to.format("%Y-%m-%d").to_string()
            ],
            |r| {
                Ok((
                    parse_date(&r.get::<_, String>(0)?)?,
                    r.get::<_, i64>(1)?.max(0) as usize,
                ))
            },
        )?;
        Ok(rows.collect::<std::result::Result<std::collections::HashMap<_, _>, _>>()?)
    }

    pub fn day_scores(
        &self,
        from: NaiveDate,
        to: NaiveDate,
        daily_target: f64,
    ) -> Result<Vec<DayScore>> {
        if from > to {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn().prepare(
            "SELECT e.date, c.id, c.weight, c.daily_cap_h, SUM(e.hours) AS hours
             FROM entries e
             JOIN titles t     ON t.id = e.title_id
             JOIN categories c ON c.id = t.category_id
             WHERE e.date >= ?1 AND e.date <= ?2
             GROUP BY e.date, c.id",
        )?;
        let rows = stmt.query_map(
            params![
                from.format("%Y-%m-%d").to_string(),
                to.format("%Y-%m-%d").to_string()
            ],
            |r| {
                Ok((
                    parse_date(&r.get::<_, String>(0)?)?,
                    crate::scoring::CategoryUsage {
                        hours: r.get(4)?,
                        weight: r.get(2)?,
                        cap_h: r.get(3)?,
                    },
                ))
            },
        )?;

        let mut by_day: std::collections::BTreeMap<NaiveDate, Vec<crate::scoring::CategoryUsage>> =
            std::collections::BTreeMap::new();
        for row in rows {
            let (date, usage) = row?;
            by_day.entry(date).or_default().push(usage);
        }

        Ok(by_day
            .into_iter()
            .map(|(date, usages)| DayScore {
                date,
                score: crate::scoring::day_score(&usages, daily_target),
            })
            .collect())
    }

    pub fn hours_on(&self, date: NaiveDate) -> Result<f64> {
        let total: f64 = self.conn().query_row(
            "SELECT COALESCE(SUM(hours), 0) FROM entries WHERE date = ?1",
            [date.format("%Y-%m-%d").to_string()],
            |r| r.get(0),
        )?;
        Ok(total)
    }

    pub fn entry_count(&self) -> Result<i64> {
        Ok(self
            .conn()
            .query_row("SELECT COUNT(*) FROM entries", [], |r| r.get(0))?)
    }

    pub fn first_entry_date(&self) -> Result<Option<NaiveDate>> {
        Ok(self
            .conn()
            .query_row("SELECT MIN(date) FROM entries", [], |r| {
                r.get::<_, Option<String>>(0)
            })?
            .as_deref()
            .map(parse_date)
            .transpose()?)
    }
}

#[derive(Debug, Clone)]
pub struct ImportCategory {
    pub name: String,
    pub weight: f64,
    pub daily_cap_h: Option<f64>,
    pub color: String,
    pub icon: String,
    pub archived: bool,
    pub sort_order: i64,
}

#[derive(Debug, Clone)]
pub struct ImportTitle {
    pub category_name: String,
    pub name: String,
    pub status: String,
}

#[derive(Debug, Clone)]
pub struct ImportEntry {
    pub date: NaiveDate,
    pub category_name: String,
    pub title_name: String,
    pub hours: f64,
    pub note: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ImportPayload {
    pub categories: Vec<ImportCategory>,
    pub titles: Vec<ImportTitle>,
    pub entries: Vec<ImportEntry>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ImportMode {
    #[default]
    Merge,
    Replace,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImportCounts {
    pub categories: usize,
    pub titles: usize,
    pub entries: usize,
    pub skipped_entries: usize,
}

pub fn entry_key(
    date: NaiveDate,
    category: &str,
    title: &str,
    hours: f64,
    note: Option<&str>,
) -> String {
    format!(
        "{}|{}|{}|{:016x}|{}",
        date.format("%Y-%m-%d"),
        category.trim().to_lowercase(),
        title.trim().to_lowercase(),
        hours.to_bits(),
        note.unwrap_or("")
    )
}

impl Db {
    pub fn all_entry_rows(&self) -> Result<Vec<EntryRow>> {
        let mut stmt = self.conn().prepare(
            "SELECT e.id, e.date, e.hours, e.note, e.created_at,
                    t.id, t.name, t.status,
                    c.id, c.name, c.color, c.icon, c.weight, c.daily_cap_h
             FROM entries e
             JOIN titles t    ON t.id = e.title_id
             JOIN categories c ON c.id = t.category_id
             ORDER BY e.date, e.created_at",
        )?;
        let rows = stmt.query_map([], row_entry_row)?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn apply_import(&self, payload: &ImportPayload, mode: ImportMode) -> Result<ImportCounts> {
        let tx = self.conn().unchecked_transaction()?;
        let mut counts = ImportCounts::default();
        if mode == ImportMode::Replace {
            tx.execute("DELETE FROM entries", [])?;
            tx.execute("DELETE FROM titles", [])?;
            tx.execute("DELETE FROM categories", [])?;
        }

        let mut cat_ids: HashMap<String, i64> = HashMap::new();
        if mode == ImportMode::Merge {
            let mut stmt = tx.prepare("SELECT id, name FROM categories")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
            for row in rows {
                let (id, name) = row?;
                cat_ids.insert(name.to_lowercase(), id);
            }
        }
        for c in &payload.categories {
            check_name(&c.name)?;
            let key = c.name.trim().to_lowercase();
            if let std::collections::hash_map::Entry::Vacant(entry) = cat_ids.entry(key) {
                tx.execute(
                    "INSERT INTO categories (name, weight, daily_cap_h, color, icon, archived, sort_order)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![c.name.trim(), c.weight, c.daily_cap_h, c.color, c.icon, c.archived as i64, c.sort_order],
                )?;
                entry.insert(tx.last_insert_rowid());
                counts.categories += 1;
            }
        }

        let mut title_ids: HashMap<(String, String), i64> = HashMap::new();
        if mode == ImportMode::Merge {
            let mut stmt = tx.prepare(
                "SELECT t.id, t.name, c.name FROM titles t JOIN categories c ON c.id = t.category_id",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?;
            for row in rows {
                let (id, name, cat) = row?;
                title_ids.insert((cat.to_lowercase(), name.to_lowercase()), id);
            }
        }
        for t in &payload.titles {
            check_name(&t.name)?;
            check_name(&t.category_name)?;
            let cat = t.category_name.trim().to_lowercase();
            let Some(&cid) = cat_ids.get(&cat) else {
                anyhow::bail!(
                    "unknown category '{}' for title '{}'",
                    t.category_name,
                    t.name
                );
            };
            let key = (cat, t.name.trim().to_lowercase());
            if let std::collections::hash_map::Entry::Vacant(entry) = title_ids.entry(key) {
                tx.execute(
                    "INSERT INTO titles (category_id, name, status) VALUES (?1, ?2, ?3)",
                    params![cid, t.name.trim(), t.status],
                )?;
                entry.insert(tx.last_insert_rowid());
                counts.titles += 1;
            }
        }

        let mut existing: HashMap<String, usize> = HashMap::new();
        if mode == ImportMode::Merge {
            let mut stmt = tx.prepare(
                "SELECT t.name, c.name, e.date, e.hours, e.note FROM entries e
                 JOIN titles t ON t.id = e.title_id
                 JOIN categories c ON c.id = t.category_id",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, f64>(3)?,
                    r.get::<_, Option<String>>(4)?,
                ))
            })?;
            for row in rows {
                let (title, cat, date, hours, note) = row?;
                *existing
                    .entry(entry_key(
                        parse_date(&date)?,
                        &cat,
                        &title,
                        hours,
                        note.as_deref(),
                    ))
                    .or_insert(0) += 1;
            }
        }
        for e in &payload.entries {
            let key = entry_key(
                e.date,
                &e.category_name,
                &e.title_name,
                e.hours,
                e.note.as_deref(),
            );
            if mode == ImportMode::Merge {
                match existing.get_mut(&key) {
                    Some(n) if *n > 0 => {
                        *n -= 1;
                        counts.skipped_entries += 1;
                        continue;
                    }
                    _ => {}
                }
            }
            let lookup = (
                e.category_name.trim().to_lowercase(),
                e.title_name.trim().to_lowercase(),
            );
            let Some(&tid) = title_ids.get(&lookup) else {
                anyhow::bail!(
                    "unknown title '{}' in category '{}'",
                    e.title_name,
                    e.category_name
                );
            };
            tx.execute(
                "INSERT INTO entries (date, title_id, hours, note, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![e.date.format("%Y-%m-%d").to_string(), tid, e.hours, e.note, now_rfc3339()],
            )?;
            counts.entries += 1;
        }

        #[cfg(test)]
        if FAIL_IMPORT.with(|c| c.replace(false)) {
            anyhow::bail!("injected import failure");
        }
        tx.commit()?;
        Ok(counts)
    }

    pub fn reset_all(&mut self) -> Result<()> {
        let tx = self.conn_mut().transaction()?;
        tx.execute_batch(
            "DELETE FROM entries; DELETE FROM titles; DELETE FROM categories;
             DELETE FROM meta WHERE key <> 'schema_version';",
        )?;
        tx.commit()?;
        self.seed()?;
        Ok(())
    }
}

fn configure(conn: &Connection) -> Result<()> {
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    Ok(())
}

fn ensure_rowcount(n: usize, what: &str) -> Result<()> {
    if n == 0 {
        anyhow::bail!("{what} affected no rows");
    }
    Ok(())
}

fn row_category(r: &Row<'_>) -> rusqlite::Result<Category> {
    Ok(Category {
        id: r.get(0)?,
        name: r.get(1)?,
        weight: r.get(2)?,
        daily_cap_h: r.get(3)?,
        color: r.get(4)?,
        icon: r.get(5)?,
        archived: r.get::<_, i64>(6)? != 0,
        sort_order: r.get(7)?,
    })
}

fn row_title(r: &Row<'_>) -> rusqlite::Result<Title> {
    Ok(Title {
        id: r.get(0)?,
        category_id: r.get(1)?,
        name: r.get(2)?,
        status: TitleStatus::from_str(&r.get::<_, String>(3)?),
    })
}

fn row_entry(r: &Row<'_>) -> rusqlite::Result<Entry> {
    Ok(Entry {
        id: r.get(0)?,
        date: parse_date(&r.get::<_, String>(1)?)?,
        title_id: r.get(2)?,
        hours: r.get(3)?,
        note: r.get(4)?,
        created_at: r.get(5)?,
    })
}

fn row_entry_row(r: &Row<'_>) -> rusqlite::Result<EntryRow> {
    Ok(EntryRow {
        id: r.get(0)?,
        date: parse_date(&r.get::<_, String>(1)?)?,
        hours: r.get(2)?,
        note: r.get(3)?,
        created_at: r.get(4)?,
        title_id: r.get(5)?,
        title_name: r.get(6)?,
        title_status: TitleStatus::from_str(&r.get::<_, String>(7)?),
        category_id: r.get(8)?,
        category_name: r.get(9)?,
        category_color: r.get(10)?,
        category_icon: r.get(11)?,
        category_weight: r.get(12)?,
        category_cap_h: r.get(13)?,
    })
}

pub fn default_db_path() -> Result<PathBuf> {
    if let Ok(p) = std::env::var("CHAOSTRACER_DB") {
        if !p.trim().is_empty() {
            return Ok(PathBuf::from(p));
        }
    }
    let dirs = directories::ProjectDirs::from("", "", "chaostracer")
        .context("could not resolve platform data directory")?;
    Ok(dirs.data_dir().join("chaostracer.sqlite"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Db {
        Db::open_in_memory().expect("in-memory db")
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn migrations_run_to_current_version() {
        let db = db();
        assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);
        let dir = std::env::temp_dir().join(format!("ct-mig-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("t.sqlite");
        assert_eq!(
            Db::open(&path).unwrap().schema_version().unwrap(),
            SCHEMA_VERSION
        );
        assert_eq!(
            Db::open(&path).unwrap().schema_version().unwrap(),
            SCHEMA_VERSION
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn seed_categories_created_once() {
        let db = db();
        let cats = db.categories().unwrap();
        assert_eq!(cats.len(), SEED_CATEGORIES.len());
        assert_eq!(cats[0].name, "Study");
        assert!((cats[0].weight - 1.0).abs() < 1e-9);
        assert!(cats.iter().all(|c| c.id > 0));
    }

    #[test]
    fn category_crud() {
        let db = db();
        let id = db
            .insert_category(Category {
                name: "Lab".into(),
                weight: 1.2,
                daily_cap_h: Some(3.0),
                color: "#123456".into(),
                icon: "⚗".into(),
                ..Category::default()
            })
            .unwrap();
        let mut c = db.category(id).unwrap().unwrap();
        assert_eq!(c.name, "Lab");
        assert_eq!(c.daily_cap_h, Some(3.0));
        c.weight = 0.5;
        c.archived = true;
        db.update_category(&c).unwrap();
        assert!(db.category(id).unwrap().unwrap().archived);
        db.delete_category(id).unwrap();
        assert!(db.category(id).unwrap().is_none());
    }

    #[test]
    fn duplicate_category_name_rejected() {
        let db = db();
        assert!(db
            .insert_category(Category {
                name: "Study".into(),
                ..Category::default()
            })
            .is_err());
    }

    #[test]
    fn empty_names_rejected() {
        let db = db();
        assert!(db
            .insert_category(Category {
                name: "   ".into(),
                ..Category::default()
            })
            .is_err());
        let id = db.categories().unwrap()[0].id;
        assert!(db.ensure_title(id, "  ").is_err());
    }

    #[test]
    fn category_entry_count_counts_cascade() {
        let db = db();
        let cat = db.categories().unwrap()[0].id;
        let t1 = db.ensure_title(cat, "One").unwrap();
        let t2 = db.ensure_title(cat, "Two").unwrap();
        assert_eq!(db.category_entry_count(cat).unwrap(), 0);
        db.insert_entry(d(2026, 11, 20), t1, 1.0, None).unwrap();
        db.insert_entry(d(2026, 11, 21), t2, 1.0, None).unwrap();
        assert_eq!(db.category_entry_count(cat).unwrap(), 2);
        db.delete_entry(db.entries_for_date(d(2026, 11, 20)).unwrap()[0].id)
            .unwrap();
        assert_eq!(db.category_entry_count(cat).unwrap(), 1);
    }

    #[test]
    fn title_crud_and_case_insensitive_dedup() {
        let db = db();
        let cat = db.categories().unwrap()[0].id;
        let a = db.ensure_title(cat, "Algebra").unwrap();
        let b = db.ensure_title(cat, "algebra").unwrap();
        assert_eq!(a, b, "same title different case must dedupe");
        let titles = db.titles(cat).unwrap();
        assert_eq!(titles.len(), 1);
        assert_eq!(titles[0].name, "Algebra");
        db.rename_title(a, "Linear Algebra").unwrap();
        assert_eq!(db.title(a).unwrap().unwrap().name, "Linear Algebra");
        db.set_title_status(a, TitleStatus::Finished).unwrap();
        assert_eq!(db.title(a).unwrap().unwrap().status, TitleStatus::Finished);
    }

    #[test]
    fn same_name_different_category_is_allowed() {
        let db = db();
        let (a, b) = (
            db.categories().unwrap()[0].id,
            db.categories().unwrap()[1].id,
        );
        let ta = db.ensure_title(a, "Dune").unwrap();
        let tb = db.ensure_title(b, "Dune").unwrap();
        assert_ne!(ta, tb);
    }

    #[test]
    fn entry_crud_and_validation() {
        let db = db();
        let cat = db.categories().unwrap()[0].id;
        let t = db.ensure_title(cat, "X").unwrap();
        let id = db
            .insert_entry(d(2026, 11, 20), t, 1.5, Some("ch 1"))
            .unwrap();
        let e = db.entry(id).unwrap().unwrap();
        assert_eq!(e.hours, 1.5);
        assert_eq!(e.date, d(2026, 11, 20));
        let mut e = e;
        e.hours = 2.25;
        e.note = None;
        db.update_entry(&e).unwrap();
        assert_eq!(db.entry(id).unwrap().unwrap().hours, 2.25);

        assert!(db.insert_entry(d(2026, 11, 20), t, 0.0, None).is_err());
        assert!(db.insert_entry(d(2026, 11, 20), t, 25.0, None).is_err());
        assert!(db.insert_entry(d(2026, 11, 20), t, f64::NAN, None).is_err());
        assert!(db
            .insert_entry(d(2026, 11, 20), 999_999, 1.0, None)
            .is_err());

        db.delete_entry(id).unwrap();
        assert!(db.entry(id).unwrap().is_none());
        assert!(db.delete_entry(id).is_err());
    }

    #[test]
    fn entries_for_date_and_range_join() {
        let db = db();
        let cats = db.categories().unwrap();
        let t1 = db.ensure_title(cats[0].id, "A").unwrap();
        let t2 = db.ensure_title(cats[1].id, "B").unwrap();
        db.insert_entry(d(2026, 11, 18), t1, 1.0, None).unwrap();
        db.insert_entry(d(2026, 11, 19), t2, 2.0, Some("n"))
            .unwrap();
        db.insert_entry(d(2026, 11, 20), t1, 0.5, None).unwrap();

        assert_eq!(db.entries_for_date(d(2026, 11, 20)).unwrap().len(), 1);
        let rows = db
            .entries_in_range(d(2026, 11, 18), d(2026, 11, 20))
            .unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[2].title_name, "A");
        assert_eq!(rows[2].category_name, "Study");
        assert_eq!(rows[0].hours, 1.0);
        assert!(db
            .entries_in_range(d(2026, 11, 20), d(2026, 11, 18))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn hours_per_category_respects_range() {
        let db = db();
        let cats = db.categories().unwrap();
        let t1 = db.ensure_title(cats[0].id, "A").unwrap();
        let t2 = db.ensure_title(cats[1].id, "B").unwrap();
        db.insert_entry(d(2026, 11, 18), t1, 1.0, None).unwrap();
        db.insert_entry(d(2026, 11, 19), t2, 2.0, None).unwrap();
        let got = db
            .hours_per_category(d(2026, 11, 1), d(2026, 11, 30))
            .unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].category.name, "Book");
        assert_eq!(got[0].hours, 2.0);
        assert_eq!(got[1].category.name, "Study");
        assert_eq!(got[1].hours, 1.0);
    }

    #[test]
    fn hours_per_category_includes_archived() {
        let db = db();
        let cats = db.categories().unwrap();
        let mut archived = cats.iter().find(|c| c.name == "Game").unwrap().clone();
        archived.archived = true;
        db.update_category(&archived).unwrap();
        let t = db.ensure_title(archived.id, "Archived title").unwrap();
        db.insert_entry(d(2026, 11, 20), t, 3.0, None).unwrap();

        let got = db
            .hours_per_category(d(2026, 11, 1), d(2026, 11, 30))
            .unwrap();
        let row = got
            .iter()
            .find(|h| h.category.id == archived.id)
            .expect("archived hours must appear in the donut");
        assert!(row.category.archived);
        assert!((row.hours - 3.0).abs() < 1e-9);
        assert!(db
            .active_categories()
            .unwrap()
            .iter()
            .all(|c| c.id != archived.id));
    }

    #[test]
    fn day_scores_end_to_end_with_cap() {
        let db = db();
        let cats = db.categories().unwrap();
        let game = cats.iter().find(|c| c.name == "Game").unwrap();
        let cap = db
            .insert_category(Category {
                name: "Capped".into(),
                weight: 0.3,
                daily_cap_h: Some(2.0),
                color: "#FBBF24".into(),
                icon: "▣".into(),
                ..Category::default()
            })
            .unwrap();
        let t = db.ensure_title(game.id, "Zelda").unwrap();
        let tc = db.ensure_title(cap, "Whatever").unwrap();
        db.insert_entry(d(2026, 11, 20), t, 8.0, None).unwrap();
        db.insert_entry(d(2026, 11, 20), tc, 3.0, None).unwrap();

        let scores = db
            .day_scores(d(2026, 11, 19), d(2026, 11, 21), 4.0)
            .unwrap();
        assert_eq!(scores.len(), 1);
        assert_eq!(scores[0].date, d(2026, 11, 20));
        assert!(
            (scores[0].score - 75.0).abs() < 1e-9,
            "score {}",
            scores[0].score
        );
    }

    #[test]
    fn stale_daily_target_meta_is_ignored() {
        let fresh = db();
        assert_eq!(fresh.meta_get("daily_target").unwrap(), None);
        fresh.meta_set("daily_target", "999").unwrap();
        let cat = fresh.categories().unwrap()[0].id;
        let t = fresh.ensure_title(cat, "Target").unwrap();
        fresh.insert_entry(d(2026, 11, 20), t, 2.0, None).unwrap();
        let scores = fresh
            .day_scores(d(2026, 11, 20), d(2026, 11, 20), 4.0)
            .unwrap();
        assert!(
            (scores[0].score - 50.0).abs() < 1e-9,
            "config is the source of truth"
        );
    }

    #[test]
    fn titles_with_stats_totals() {
        let db = db();
        let cat = db.categories().unwrap()[0].id;
        let a = db.ensure_title(cat, "A").unwrap();
        let b = db.ensure_title(cat, "B").unwrap();
        db.insert_entry(d(2026, 11, 10), a, 1.0, None).unwrap();
        db.insert_entry(d(2026, 11, 18), a, 2.0, None).unwrap();
        db.insert_entry(d(2026, 11, 12), b, 0.5, None).unwrap();
        let stats = db.titles_with_stats(cat).unwrap();
        let a_stats = stats.iter().find(|s| s.title.id == a).unwrap();
        assert_eq!(a_stats.total_hours, 3.0);
        assert_eq!(a_stats.last_logged, Some(d(2026, 11, 18)));
        assert_eq!(a_stats.entry_count, 2);
        let b_stats = stats.iter().find(|s| s.title.id == b).unwrap();
        assert_eq!(b_stats.total_hours, 0.5);
    }

    #[test]
    fn merge_titles_moves_entries() {
        let db = db();
        let cat = db.categories().unwrap()[0].id;
        let a = db.ensure_title(cat, "A").unwrap();
        let b = db.ensure_title(cat, "B").unwrap();
        db.insert_entry(d(2026, 11, 20), a, 1.0, None).unwrap();
        db.merge_titles(a, b).unwrap();
        assert!(db.title(a).unwrap().is_none());
        let entries = db.entries_for_date(d(2026, 11, 20)).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title_id, b);
        assert!(db.merge_titles(b, b).is_err());
    }

    #[test]
    fn merge_titles_rolls_back_on_failure() {
        let db = db();
        let cat = db.categories().unwrap()[0].id;
        let a = db.ensure_title(cat, "A").unwrap();
        db.insert_entry(d(2026, 11, 20), a, 1.0, None).unwrap();
        let missing_to = a + 10_000;
        assert!(db.title(missing_to).unwrap().is_none());
        assert!(db.merge_titles(a, missing_to).is_err());

        assert!(db.title(a).unwrap().is_some());
        let entries = db.entries_for_date(d(2026, 11, 20)).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].title_id, a);
    }

    #[test]
    fn rename_title_rejects_case_insensitive_collision() {
        let db = db();
        let cat = db.categories().unwrap()[0].id;
        let a = db.ensure_title(cat, "Alpha").unwrap();
        let b = db.ensure_title(cat, "Beta").unwrap();
        assert!(db.rename_title(a, "beta").is_err());
        assert_eq!(db.title(a).unwrap().unwrap().name, "Alpha");
        db.rename_title(a, "alpha").unwrap();
        assert_eq!(db.title(a).unwrap().unwrap().name, "alpha");
        assert_eq!(db.title(b).unwrap().unwrap().name, "Beta");
    }

    #[test]
    fn merge_titles_rejects_cross_category_and_missing_source() {
        let db = db();
        let cats = db.categories().unwrap();
        let a = db.ensure_title(cats[0].id, "A").unwrap();
        let b = db.ensure_title(cats[1].id, "B").unwrap();
        db.insert_entry(d(2026, 11, 20), a, 1.0, None).unwrap();
        assert!(db.merge_titles(a, b).is_err());
        assert!(db.merge_titles(a + 10_000, a).is_err());
        assert!(db.title(a).unwrap().is_some());
        assert_eq!(db.entries_for_date(d(2026, 11, 20)).unwrap().len(), 1);
    }

    #[test]
    fn add_entry_ensuring_title_is_atomic_on_bad_hours() {
        let db = db();
        let cat = db.categories().unwrap()[0].id;
        assert!(db
            .add_entry_ensuring_title(d(2026, 11, 20), cat, "Ghost", 0.0, None)
            .is_err());
        assert!(db
            .title_by_name_in_category(cat, "Ghost")
            .unwrap()
            .is_none());
        let id = db
            .add_entry_ensuring_title(d(2026, 11, 20), cat, "Real", 1.5, None)
            .unwrap();
        let again = db
            .add_entry_ensuring_title(d(2026, 11, 20), cat, "real", 1.0, None)
            .unwrap();
        assert_ne!(id, again);
        assert_eq!(db.titles(cat).unwrap().len(), 1);
        assert_eq!(db.entry_count().unwrap(), 2);
    }

    #[test]
    fn deleting_category_cascades() {
        let db = db();
        let cat = db.categories().unwrap()[0].id;
        let t = db.ensure_title(cat, "A").unwrap();
        db.insert_entry(d(2026, 11, 20), t, 1.0, None).unwrap();
        db.delete_category(cat).unwrap();
        assert_eq!(db.entry_count().unwrap(), 0);
    }

    #[test]
    fn first_entry_date_tracks_minimum() {
        let db = db();
        assert_eq!(db.first_entry_date().unwrap(), None);
        let cat = db.categories().unwrap()[0].id;
        let t = db.ensure_title(cat, "A").unwrap();
        db.insert_entry(d(2026, 11, 18), t, 1.0, None).unwrap();
        db.insert_entry(d(2026, 11, 10), t, 1.0, None).unwrap();
        assert_eq!(db.first_entry_date().unwrap(), Some(d(2026, 11, 10)));
    }

    #[test]
    fn schema_stored_in_meta() {
        let db = db();
        let raw: String = db
            .conn()
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(raw, SCHEMA_VERSION.to_string());
    }

    #[test]
    fn counts_per_date_groups_range() {
        let db = db();
        let cat = db.categories().unwrap()[0].id;
        let t = db.ensure_title(cat, "Counts").unwrap();
        db.insert_entry(d(2026, 11, 18), t, 1.0, None).unwrap();
        db.insert_entry(d(2026, 11, 18), t, 1.0, None).unwrap();
        db.insert_entry(d(2026, 11, 20), t, 1.0, None).unwrap();
        let counts = db
            .counts_per_date(d(2026, 11, 18), d(2026, 11, 19))
            .unwrap();
        assert_eq!(counts.get(&d(2026, 11, 18)), Some(&2));
        assert_eq!(counts.get(&d(2026, 11, 20)), None);
    }
}
