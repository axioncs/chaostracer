# Changelog

## 0.2.2 — 2026-12-26

### Added

- A license file for the mascot art (`assets/mascot/LICENSE`), installed by the
  Nix package and declared in its metadata.
- Release workflows fail if the tag is not `v` plus the `Cargo.toml` version.
- README: Cachix and pacman install steps, how the score works, a screenshot.

### Changed

- Mascot images are decoded on a background thread. The previous sprite stays on
  screen until the next one is ready.
- A Replace import now writes a timestamped backup first, and does nothing if
  the backup fails.
- Backups never overwrite an existing backup.

### Fixed

- An `assets/` folder in the working directory no longer overrides the installed
  assets.
- Switching mascot packs frees the old pack's textures (the fallback pack stays).
- JSON and CSV exports, including backups, are written atomically.

## 0.2.1 — 2026-12-21

### Fixed

- The mascot no longer morphs slowly between two expressions when the app
  opens: the initial mood now resolves instantly instead of crossfading from
  the placeholder mood, which also ignored the motion setting. Mood changes
  during a session still crossfade as before.

## 0.2.0 — 2026-12-21

### Changed

- Upgraded egui/eframe from 0.33.3 to 0.38.1: the default renderer is now
  `wgpu`, text is rasterized with hinting, missing glyphs fall back to
  system fonts, and the app entry point is split into `logic` and `ui`.
- Raised the minimum Rust version to 1.95, as required by egui 0.36.
- The edit-entry date picker works on jiff dates, as required by
  egui_extras 0.38; stored dates remain chrono ISO dates.
- All six mascot packs were upscaled from 900x1200 to 1800x2400 with
  edge-clean sharpening; alpha and colours are preserved and no halos were
  introduced.

### Fixed

- The app is no longer flagged as unresponsive by the compositor (Hyprland's
  "Application Not Responding" dialog) when its window sits on another
  workspace: repaints are no longer requested while unfocused, so the event
  loop keeps answering `xdg_wm_base.ping`.

## 0.1.3 — 2026-12-13

### Fixed

- Edit entry, Library rename, and category icon, colour and daily cap changes
  were discarded instead of saved.
- Title suggestions were laid out off screen.
- Undo failed if a new entry had reused the deleted entry's id.
- Escape now cancels a category rename instead of saving it.
- `on_idle` dialogue lines now appear after 30 minutes without a new entry.
- With animations off, the score ring, entry slide-in and speech bubble no
  longer animate.
- Daily cap has a 0.25 h minimum and an empty icon falls back to `•`, so
  exports stay importable.
- Desktop entry `StartupWMClass` matches the app id.

### Packaging

- Minimum Rust version corrected to 1.89, as required by the Linux
  dependency tree.

## 0.1.2 — 2026-12-12

### Changed

- Reduce motion is now on by default. The Appearance setting is presented
  as "Turn on animations" (opt-in); existing configurations keep their
  stored `reduce_motion` value.

## 0.1.1 — 2026-12-11

### Packaging

- Nix: version derived from `Cargo.toml` instead of a duplicated literal;
  LICENSE installed to `share/licenses/chaostracer`; `cargo-test` flake
  check added. `sqlite` remains a Nix build/runtime library: in the Nix
  sandbox libsqlite3-sys links the system sqlite3 dynamically (the same
  reason nixpkgs carries a libsqlite3-sys crate override adding it), even
  though plain cargo and Arch builds statically link the bundled
  amalgamation.
- Arch: unused `sqlite` dependency removed from the PKGBUILD (verified:
  the shipped binary has no `libsqlite3.so.0` NEEDED entry).
- Nix: the release workflow pushes each built package to the
  `chaostracer` binary cache on Cachix, so NixOS installations
  substitute the prebuilt package instead of compiling Rust at
  install time.

### CI

- GitHub Actions gate (fmt, clippy, test, Nix package build) on push to
  `main` and on pull requests. Tests were previously only run locally.

### Documentation

- README mascot section corrected: six packs, seven moods, 900x1200,
  user override directory.

## 0.1.0 — 2026-12-10

First release. Today / Stats / Library / Settings screens, SQLite storage
with JSON/CSV import-export, six mascot packs with mood dialogues, Nix
flake packaging and Arch package via axioncs/pkgs.
