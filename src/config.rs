use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    Compact,
    #[default]
    Comfortable,
    Spacious,
}

impl Density {
    pub fn factor(self) -> f32 {
        match self {
            Density::Compact => 0.8,
            Density::Comfortable => 1.0,
            Density::Spacious => 1.25,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Density::Compact => "Compact",
            Density::Comfortable => "Comfortable",
            Density::Spacious => "Spacious",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub daily_target_hours: f64,
    pub streak_threshold: f64,
    pub skip_empty_days: bool,
    pub ema_alpha: f64,
    pub accent: String,
    pub ui_scale: f64,
    pub text_scale: f64,
    pub density: Density,
    pub card_radius: f64,
    pub reduce_motion: bool,
    pub mascot_enabled: bool,
    pub mascot: String,
    pub mascot_size: f64,
    pub bubble_interval_secs: u64,
    pub mascot_dev: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            daily_target_hours: 4.0,
            streak_threshold: 60.0,
            skip_empty_days: false,
            ema_alpha: 0.2,
            accent: "#A78BFA".to_string(),
            ui_scale: 1.0,
            text_scale: 1.0,
            density: Density::Comfortable,
            card_radius: 28.0,
            reduce_motion: false,
            mascot_enabled: true,
            mascot: crate::mascot::MASCOT_DEFAULT.to_string(),
            mascot_size: 1.0,
            bubble_interval_secs: 90,
            mascot_dev: false,
        }
    }
}

impl Config {
    pub fn sanitize(&mut self) {
        if !self.daily_target_hours.is_finite() || self.daily_target_hours <= 0.0 {
            self.daily_target_hours = Config::default().daily_target_hours;
        }
        if !self.streak_threshold.is_finite() {
            self.streak_threshold = Config::default().streak_threshold;
        }
        self.streak_threshold = self.streak_threshold.clamp(0.0, 100.0);
        if !self.ema_alpha.is_finite() {
            self.ema_alpha = Config::default().ema_alpha;
        }
        self.ema_alpha = self.ema_alpha.clamp(0.0, 1.0);
        if !self.ui_scale.is_finite() || self.ui_scale <= 0.0 {
            self.ui_scale = 1.0;
        }
        self.ui_scale = self.ui_scale.clamp(0.8, 2.0);
        if !self.text_scale.is_finite() || self.text_scale <= 0.0 {
            self.text_scale = 1.0;
        }
        self.text_scale = self.text_scale.clamp(0.85, 1.3);
        if !self.card_radius.is_finite() {
            self.card_radius = Config::default().card_radius;
        }
        self.card_radius = self.card_radius.clamp(0.0, 40.0);
        if !self.mascot_size.is_finite() || self.mascot_size <= 0.0 {
            self.mascot_size = 1.0;
        }
        self.mascot_size = self.mascot_size.clamp(0.25, 4.0);
        self.bubble_interval_secs = self.bubble_interval_secs.clamp(10, 3600);
        if !crate::mascot::is_valid_mascot(&self.mascot) {
            self.mascot = crate::mascot::MASCOT_DEFAULT.to_string();
        }
        if !crate::theme::is_valid_hex(&self.accent) {
            self.accent = Config::default().accent;
        }
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e).with_context(|| format!("read {}", path.display())),
        };
        match toml::from_str::<Config>(&text) {
            Ok(mut c) => {
                c.sanitize();
                Ok(c)
            }
            Err(e) => {
                let _ = std::fs::rename(path, path.with_extension("toml.bak"));
                eprintln!(
                    "chaostracer: config at {} is invalid ({e}); backed up to config.toml.bak and using defaults",
                    path.display()
                );
                Ok(Self::default())
            }
        }
    }

    pub fn to_toml(&self) -> Result<String> {
        toml::to_string_pretty(self).context("serialize config")
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create config directory {}", parent.display()))?;
        }
        let text = self.to_toml()?;
        let tmp = path.with_extension("toml.tmp");
        {
            let mut file =
                std::fs::File::create(&tmp).with_context(|| format!("write {}", tmp.display()))?;
            use std::io::Write;
            file.write_all(text.as_bytes())
                .with_context(|| format!("write {}", tmp.display()))?;
            file.sync_all()
                .with_context(|| format!("write {}", tmp.display()))?;
        }
        std::fs::rename(&tmp, path).with_context(|| format!("write {}", path.display()))?;
        #[cfg(unix)]
        if let Some(parent) = path.parent() {
            if let Ok(dir) = std::fs::File::open(parent) {
                let _ = dir.sync_all();
            }
        }
        Ok(())
    }

    pub fn load_default() -> Result<(Self, PathBuf)> {
        let path = default_config_path()?;
        let cfg = Self::load(&path)?;
        Ok((cfg, path))
    }
}

pub fn default_config_path() -> Result<PathBuf> {
    if let Ok(p) = std::env::var("CHAOSTRACER_CONFIG") {
        if !p.trim().is_empty() {
            return Ok(PathBuf::from(p));
        }
    }
    let dirs = directories::ProjectDirs::from("", "", "chaostracer")
        .context("could not resolve platform config directory")?;
    Ok(dirs.config_dir().join("config.toml"))
}

pub fn dialogues_path() -> Result<PathBuf> {
    let config = default_config_path()?;
    Ok(config
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .join("dialogues.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("ct-cfg-{}-{name}", std::process::id()));
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn defaults_match_spec() {
        let c = Config::default();
        assert_eq!(c.daily_target_hours, 4.0);
        assert_eq!(c.streak_threshold, 60.0);
        assert!(!c.skip_empty_days);
        assert_eq!(c.ema_alpha, 0.2);
        assert_eq!(c.accent, "#A78BFA");
        assert_eq!(c.ui_scale, 1.0);
        assert_eq!(c.text_scale, 1.0);
        assert_eq!(c.density, Density::Comfortable);
        assert_eq!(c.card_radius, 28.0);
        assert!(!c.reduce_motion);
        assert_eq!(c.bubble_interval_secs, 90);
        assert_eq!(c.mascot, "nova");
        assert!(!c.mascot_dev);
    }

    #[test]
    fn missing_file_yields_defaults() {
        let p = tmp("missing");
        assert_eq!(Config::load(&p).unwrap(), Config::default());
    }

    #[test]
    fn round_trip_through_disk() {
        let p = tmp("roundtrip");
        let c = Config {
            daily_target_hours: 6.5,
            mascot_enabled: false,
            ..Config::default()
        };
        c.save(&p).unwrap();
        assert!(!p.with_extension("toml.tmp").exists());
        let back = Config::load(&p).unwrap();
        assert_eq!(back, c);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let p = tmp("unknown");
        std::fs::write(&p, "daily_target_hours = 3.0\nnope = 1\n[extra]\nfoo = 2\n").unwrap();
        let c = Config::load(&p).unwrap();
        assert_eq!(c.daily_target_hours, 3.0);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn partial_file_keeps_other_defaults() {
        let p = tmp("partial");
        std::fs::write(&p, "accent = \"#FF0000\"\n").unwrap();
        let c = Config::load(&p).unwrap();
        assert_eq!(c.accent, "#FF0000");
        assert_eq!(c.daily_target_hours, 4.0);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn corrupt_file_is_backed_up_and_defaults_used() {
        let p = tmp("corrupt");
        std::fs::write(&p, "this is not toml =\n").unwrap();
        let c = Config::load(&p).unwrap();
        assert_eq!(c, Config::default());
        let bak = p.with_extension("toml.bak");
        assert!(bak.exists(), "corrupt config should be moved aside");
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(&bak);
    }

    #[test]
    fn invalid_accent_falls_back_to_default() {
        let p = tmp("bad-accent");
        std::fs::write(&p, "accent = \"not-a-colour\"\n").unwrap();
        assert_eq!(Config::load(&p).unwrap().accent, "#A78BFA");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn sanitize_clamps_nonsense() {
        let mut c = Config {
            daily_target_hours: 0.0,
            streak_threshold: 500.0,
            ema_alpha: 9.0,
            ui_scale: 9.0,
            text_scale: 5.0,
            card_radius: f64::NAN,
            mascot_size: -1.0,
            mascot: "bogus".to_string(),
            bubble_interval_secs: 0,
            ..Config::default()
        };
        c.sanitize();
        assert!(c.daily_target_hours > 0.0);
        assert_eq!(c.streak_threshold, 100.0);
        assert_eq!(c.ema_alpha, 1.0);
        assert_eq!(c.ui_scale, 2.0);
        assert_eq!(c.text_scale, 1.3);
        assert_eq!(c.card_radius, 28.0);
        assert_eq!(c.mascot_size, 1.0);
        assert_eq!(c.mascot, "nova");
        assert!(c.bubble_interval_secs >= 10);
    }

    #[test]
    fn density_factors_scale_spacing_only() {
        assert_eq!(Density::Compact.factor(), 0.8);
        assert_eq!(Density::Comfortable.factor(), 1.0);
        assert_eq!(Density::Spacious.factor(), 1.25);
        assert_eq!(Density::default(), Density::Comfortable);
    }
}
