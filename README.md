# ChaosTracer

A native desktop productivity meter. Log hours per activity, get a daily score,
rolling averages and streaks, and a reactive mascot.

## Build and run

```sh
cargo build --release
cargo run --release
```

With Nix:

```sh
nix build
nix run
```

The Nix package installs assets under `$out/share/chaostracer/assets` and wraps
the binary with the Wayland/X11 libraries it needs. Asset lookup order is
`$CHAOSTRACER_ASSETS`, then `./assets`, then the installed share directory.

## Usage

- **Today** — quick-add bar at the bottom, score ring, entry cards and mascot.
  Enter submits, Esc clears. Older entries can be backfilled by editing an entry's date afterwards.
- **Stats** — 7/30/90-day charts, heatmap, category donut and insights.
- **Library** — collapsible category groups, status pills, search and sort,
  detail panel, rename, same-category merge and delete.
- **Settings** — categories, scoring, theme, mascot and data import/export.
  Changes persist immediately.

Keyboard shortcuts: `Ctrl+N` focuses quick-add, `Ctrl+1`..`Ctrl+4` switch
screens, `Ctrl+Z` restores the last deleted entry.

Minimum window size is 960x640. Below 1100 px wide the mascot panel switches to a
compact layout.

## Files

- Database: `ProjectDirs` data dir / `chaostracer.sqlite` (override with
  `CHAOSTRACER_DB`).
- Config: config dir / `config.toml` (override with `CHAOSTRACER_CONFIG`).
- Log: `chaostracer.log.<date>` (daily rotation) in the data dir.
- Dialogues: config dir / `dialogues.toml`; the embedded copy is the fallback.
- Mascot overrides: config dir / `mascots/<pack>/<mood>.png` (optional).
- Exports: `<data dir>/exports/`. Reset backups: `<data dir>/`.

## Mascot art

`assets/mascot/` holds six selectable packs — `akane`, `aoi`, `camille`,
`mochi`, `nova`, `violet` (chosen in Settings) — each with seven transparent
RGBA PNGs at 1800x2400, one per mood: `sleepy.png`, `idle.png`, `scorn.png`,
`angry.png`, `nudging.png`, `happy.png`, `ecstatic.png`. All packs must share
the same canvas and anchor so swapping moods or packs does not jump.
Optional `*_blink.png` variants replace the procedural blink squash when
present. Optional `*_talk.png` variants alternate with the normal frame while
the speech bubble is typing (~140 ms). Missing files fall back to a labeled
placeholder; the app never panics on absent art. A pack placed in
`<config dir>/mascots/<pack>/` with the same layout overrides the installed
art.

The art in `assets/mascot` is licensed separately from the code: all rights
reserved by the repository owner unless noted.

## Credits

- UI font: Nunito, Copyright 2014 The Nunito Project Authors, licensed under
  the SIL Open Font License 1.1 (`assets/fonts/OFL.txt`).
- Glyph fallback: DejaVu Sans, © 2003–2016 the DejaVu authors, under its permissive license (https://dejavu-fonts.github.io/).
- GUI framework: egui/eframe by Emil Ernerfeldt and contributors
  (MIT/Apache-2.0).

## Dialogues

`dialogues.toml` uses `[mood.<key>]` and `[event.<key>]` tables with a `lines`
array. Placeholders: `{hours}`, `{title}`, `{category}`, `{score}`, `{streak}`.
Event keys are generic (`on_log_high_weight`, `on_log_low_weight` and their
`_low_score` variants, `on_streak`, `on_idle`, `on_first_launch`). Copy the
embedded default into the config dir and use **Reload dialogues** in Settings.

## License

The code is released under the MIT License (`LICENSE`). Bundled Nunito fonts
are under the SIL Open Font License 1.1 (`assets/fonts/OFL.txt`). Mascot art is
licensed separately; see the note above.
