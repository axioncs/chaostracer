# ChaosTracer

A native desktop productivity meter. Log hours per activity, get a daily score,
rolling averages and streaks, and a reactive mascot.

![Today screen with the score ring, entry list, quick-add bar and mascot](docs/screenshot.png)

## Install

### NixOS (flake input, with the binary cache)

Add the input to your system flake, and pass `inputs` to your modules
(`specialArgs` for NixOS, `extraSpecialArgs` for Home Manager):

```nix
inputs.chaostracer.url = "github:axioncs/chaostracer";
```

Add the cache and the package:

```nix
# NixOS module
nix.settings = {
  extra-substituters = [ "https://chaostracer.cachix.org" ];
  extra-trusted-public-keys = [
    "chaostracer.cachix.org-1:Qm9wcuPN75g/UTdB++rM+ka52ER3G1uyvyFiP2yNAqY="
  ];
};

environment.systemPackages = [
  inputs.chaostracer.packages.${pkgs.stdenv.hostPlatform.system}.default
];
```

Do not set `inputs.chaostracer.inputs.nixpkgs.follows`: it changes the build, so
the cache no longer matches. The cache is filled for releases and for the weekly
`flake.lock` updates; other commits build locally. The cache settings must be
active before they help, so if Nix starts compiling on the first switch, apply
the `nix.settings` block on its own first.

### Arch Linux (pacman)

Packages come from [axioncs/pkgs](https://github.com/axioncs/pkgs) and are
signed. Import the key, and check that the fingerprint is
`7E052005838B70A093E4C276BB2C78B9FD4D50D8` before trusting it:

```sh
curl -fsSLO https://raw.githubusercontent.com/axioncs/pkgs/HEAD/axioncs.gpg
gpg --show-keys --with-fingerprint axioncs.gpg
sudo pacman-key --add axioncs.gpg
sudo pacman-key --lsign-key 7E052005838B70A093E4C276BB2C78B9FD4D50D8
```

Add to `/etc/pacman.conf`:

```ini
[axioncs]
SigLevel = Required
Server = https://github.com/axioncs/pkgs/releases/download/repo
```

Then:

```sh
sudo pacman -Syu chaostracer
```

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
`$CHAOSTRACER_ASSETS`, then the installed share directory (set at build time
with `CHAOS_NIX_ASSETS`), then `./assets`.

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

## How the score works

Each category has a weight from 0 to 2 and an optional daily cap in hours. For
one day:

```text
points per category = min(hours that day, cap) × weight
score               = min(100, sum of points / daily target × 100)
```

The cap applies to the category's total for the day, not to each entry. The
daily target defaults to 4 hours. The starting categories have no caps and are
weighted Study 1.0, Book 0.9, Series/Movie 0.4 and Game 0.3.

For example, with a target of 4 h, 2 h of Study and 3 h of Game give
`2 × 1.0 + 3 × 0.3 = 2.9` points, a score of 72.5.

- **Rolling averages** (7 and 30 days) count a day with no entries as 0, unless
  **skip empty days** is on.
- **All-time average** starts at your first entry and follows the same setting.
- **EMA** is an average that favours recent days (smoothing 0.2 by default).
- **Streak** is the run of consecutive days at or above the threshold (60 by
  default). Today does not break a streak while it is still below the threshold.

Scores are computed from the entries each time, so changing a weight, cap or
target also changes past scores.

## Files

- Database: `ProjectDirs` data dir / `chaostracer.sqlite` (override with
  `CHAOSTRACER_DB`).
- Config: config dir / `config.toml` (override with `CHAOSTRACER_CONFIG`).
- Log: `chaostracer.log.<date>` (daily rotation) in the data dir.
- Dialogues: config dir / `dialogues.toml`; the embedded copy is the fallback.
- Mascot overrides: config dir / `mascots/<pack>/<mood>.png` (optional).
- Exports: `<data dir>/exports/`. Backups made before **Reset** and before a
  **Replace** import: `<data dir>/`.

## Mascot art

`assets/mascot/` holds six selectable packs — `akane`, `aoi`, `camille`,
`mochi`, `nova`, `violet` (chosen in Settings) — each with seven transparent
RGBA PNGs at 1800x2400, one per mood: `sleepy.png`, `idle.png`, `scorn.png`,
`angry.png`, `nudging.png`, `happy.png`, `ecstatic.png`. All packs must share
the same canvas and anchor so swapping moods or packs does not jump.
Optional `*_blink.png` variants replace the procedural blink squash when
present. Optional `*_talk.png` variants alternate with the normal frame while
the speech bubble is typing (~140 ms). Missing files fall back to a labeled
placeholder; the app never panics on absent art. Images are decoded in the
background, and only the selected pack and the `nova` fallback stay loaded. A pack placed in
`<config dir>/mascots/<pack>/` with the same layout overrides the installed
art.

The art in `assets/mascot` is licensed separately from the code: all rights
reserved by the repository owner (`assets/mascot/LICENSE`).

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
all rights reserved (`assets/mascot/LICENSE`).
