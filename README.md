# Kids Visual Routine & Chore Board

[![CI](https://github.com/sumoward/omarchy-kids-routine-board/actions/workflows/ci.yml/badge.svg)](https://github.com/sumoward/omarchy-kids-routine-board/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-1f7a4c.svg)](LICENSE)
[![Omarchy](https://img.shields.io/badge/Omarchy-Quattro-2b6777.svg)](https://omarchy.org)
[![Rust + QML](https://img.shields.io/badge/Stack-Rust%20%2B%20QML-dea584.svg)](rust/Cargo.toml)

An [Omarchy Quattro](https://omarchy.org/manual/shell-plugins/) shell plugin (`io.github.sumoward.kids-routine-board`) built with a **Rust backend** and a **thin QML UI**.

Helps kids breeze through **Morning**, **After School**, **Bedtime**, and **Weekend** checklists with big visual cards, circular countdown rings for timed tasks (like 2-minute toothbrushing), daily streaks, a star jar, and a **parent-PIN-protected reward ledger**.

## Features

- **Multi-child profiles**: Switch between kids directly in the panel; each child has independent routines, daily logs, streaks, rewards, and star ledger.
- **Scheduled routines & bar reminders**: Automatically activates the matching routine by local day/time window (Morning, After School, Bedtime, Weekend) and highlights the bar widget (`☀️ 3/5 ★ · 🪥 Brush teeth`) when unfinished steps are due.
- **Visual countdown rings**: Canvas-drawn circular countdown ring for timed steps (e.g. 2:00 Brush teeth, 5:00 Tidy room) that auto-checks the step when finished.
- **Streaks & celebratory feedback**: Tracks current and best daily streaks (preserving yesterday's streak until end-of-day) and awards routine completion bonus stars once per day.
- **Parent-PIN-protected reward ledger**:
  - Argon2id-hashed PIN with per-user random salt and brute-force lockout (5 attempts → 30s cooldown).
  - PIN is **never** accepted as a CLI argument — only over stdin JSON-lines.
  - Protects adding/removing kids, editing routines/rewards, star adjustments, and reward redemptions.
- **Atomic local state**: Saved to `~/.local/state/omarchy-kids-routines/state.json` via temp-file + `fsync` + atomic rename with `0600` permissions.

## Dependencies

### Build Dependencies
- **Rust toolchain** (`rustc` and `cargo`, edition 2024 / Rust 1.85+)

### Runtime Dependencies
- **Omarchy Quattro (4.5+)** running `omarchy-shell` (Quickshell / Qt 6)
- No external database, daemon manager, or network access required — everything runs locally.

## Installation

1. Add the plugin to Omarchy:

```bash
omarchy plugin add https://github.com/sumoward/omarchy-kids-routine-board.git
```

2. Build the Rust backend binary into the plugin's `bin/` directory:

```bash
~/.config/omarchy/plugins/io.github.sumoward.kids-routine-board/scripts/build-backend.sh
```

3. Enable and place the bar widget:

```bash
omarchy plugin enable io.github.sumoward.kids-routine-board
omarchy bar put io.github.sumoward.kids-routine-board --section right
```

## Updating

```bash
omarchy plugin update io.github.sumoward.kids-routine-board
~/.config/omarchy/plugins/io.github.sumoward.kids-routine-board/scripts/build-backend.sh
```

## Removal / Uninstall

```bash
omarchy plugin remove io.github.sumoward.kids-routine-board
```

To also remove locally stored routines, streaks, and star ledger data:

```bash
rm -rf "${XDG_STATE_HOME:-$HOME/.local/state}/omarchy-kids-routines"
```

## Architecture

```
.
├── manifest.json             # Omarchy Quattro plugin manifest (bar-widget, category: Kids)
├── BarWidget.qml             # Compact bar widget + scheduled reminder polling
├── Panel.qml                 # KeyboardPanel UI (Checklist, Star Jar, Parent Mode)
├── CountdownRing.qml         # Canvas circular countdown timer ring
├── PlainText.qml             # Plain-text Text wrapper (textFormat: Text.PlainText)
├── Helpers.js                # Markup neutralization & duration formatting
├── i18n/en.json              # English localization catalog
├── scripts/build-backend.sh  # Builds release Rust binary into ./bin/omarchy-kids-routines
└── rust/                     # Rust crate (omarchy-kids-routines)
    └── src/
        ├── models.rs         # Profiles, routines, steps, schedules, rewards, ledger
        ├── pin.rs            # Argon2id PIN hashing, verification, and lockout
        ├── schedule.rs       # Time/day routine resolution & reminder detection
        ├── streaks.rs        # Progress & consecutive-day streak math
        ├── ledger.rs         # Star balance arithmetic & reward redemption
        ├── storage.rs        # Atomic JSON persistence (fsync + rename, 0600)
        ├── protocol.rs       # JSON-lines request/response handler
        └── main.rs           # daemon / oneshot / bar-summary CLI
```

## JSON-Lines Backend Protocol

The compiled binary `bin/omarchy-kids-routines` supports:
- `omarchy-kids-routines daemon` — persistent newline-delimited JSON request/response loop over stdin/stdout (used by `Panel.qml`).
- `omarchy-kids-routines oneshot` — processes a single JSON request line from stdin.
- `omarchy-kids-routines bar-summary` — prints the active bar widget summary JSON (used by `BarWidget.qml`).

Override the state directory for testing with `OMARCHY_KIDS_STATE_DIR=/path/to/dir` or `--state-file /path/to/state.json`.

## Development & Verification

```bash
cd rust
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
```

On an Omarchy desktop, validate the plugin folder and QML imports:

```bash
omarchy plugin validate ~/.config/omarchy/plugins/io.github.sumoward.kids-routine-board
qmllint -I "$OMARCHY_PATH/shell" BarWidget.qml Panel.qml CountdownRing.qml PlainText.qml
```

## License

MIT — see [LICENSE](LICENSE).

## Documentation

- Wiki: https://github.com/sumoward/omarchy-kids-routine-board/wiki
- Contributing: [CONTRIBUTING.md](CONTRIBUTING.md)
- Security: [SECURITY.md](SECURITY.md)
- Code of conduct: [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)

## Styling

Financial Times look and feel: salmon paper (`#fff1e5`), dark ink (`#33302e`), claret (`#990f3d`) and teal (`#0d7680`) accents, clean rules and serif display headings. Status colours for warnings/errors are retained. Preview images may need recapture on Omarchy to reflect the current styling.
