# UI Review: Indoor Ride (RustRide fork), desktop app

**Audited:** 2026-12-19
**Scope:** every screen in `src/ui/` (theme, chart, screens) and the shell in `src/app.rs`
**Stack:** Rust, egui/eframe 0.33 (immediate-mode, wgpu), default egui fonts (Ubuntu Light, Hack monospace), AccessKit enabled through eframe's default features
**Baseline:** the repo's own tokens in `src/ui/theme.rs` (`DarkTheme`, `LightTheme`, `zone_colors`). There is no style guide or spacing/type scale, so spacing and type are judged against abstract standards.
**Screenshots:** captured from the running app on a 1280x800 virtual display (Linux, no Bluetooth, no keychain), saved in `.ui-review/` (gitignored). The ride screen needs a connected trainer, so it uses captures from the Phase 4 checks (2026-12-15), which predate the in-ride chart and the waiting banner. Phone and tablet sizes don't apply to this desktop app.

---

## Pillar Scores

| Pillar | Score | Key finding |
|--------|-------|-------------|
| 1. Copywriting | 3/4 | Plain, specific and honest copy; a few context-free labels ("Save", "Apply", "Fit"), a generic tagline and a placeholder rider name |
| 2. Visuals | 2/4 | The ride screen is excellent; Home has no focal point and the work screens are dense text with small, equal-weight buttons |
| 3. Color | 2/4 | Theme tokens don't reach buttons; 14 hard-coded colours in 7 files, three reds and two zone palettes; amber text is 1.7:1 in the light theme |
| 4. Typography | 2/4 | Body text is egui's 13 pt default; 7+ sizes with no scale; bold monospace mixed into prose panels |
| 5. Spacing | 3/4 | Spacing mostly on a 4-pt rhythm, but controls are 18 pt tall and screens sit 8 pt from the window edge |
| 6. Experience design | 3/4 | Loading, empty and error states exist almost everywhere; Settings has no Back, disabled actions often don't say why, and targets are small |

**Overall: 15/24**

---

## Priority Fixes

1. **Amber and red status text fail contrast in the light theme** (BLOCKER): the "too hard" amber (251,188,4) on white is 1.7:1, so a workout flagged above the steady max (`workout_library.rs:225`, `:571`, `:626`, `:660`) is nearly invisible, and the error red (234,67,53) is 3.9:1 (AA needs 4.5:1). Fix: theme-aware `warning`/`error` tokens with a darker light-theme variant (for example amber #8A5A00 and red #B3261E on white, both above 4.5:1).
2. **Theme colours don't reach buttons** (WARNING): `theme.rs:277-278` and `:305-306` set `bg_fill`, but egui 0.33 buttons paint `weak_bg_fill`, so every button uses egui's stock grey (60,60,60), not `CARD_BG` (38,38,48); sampled in `01-home.png`. Fix: set `weak_bg_fill` (inactive, hovered, active) from the tokens.
3. **Home has no primary action** (WARNING): "Start a ride", "Workouts" and "Plan a week" are identical grey 280x60 buttons in secondary-grey text (`home.rs:56-90`, `01-home.png`). Fix: make "Start a ride" the one filled accent button and the other two outlined.
4. **Settings can't be left except by Save or Cancel** (WARNING): every other screen has "⬅ Back" at top left; Settings has a heading only (`settings.rs:258`), with Save and Cancel mid-page (`settings.rs:337-343`). Fix: the same Back control at top left, discarding changes like Cancel does.
5. **Controls are 18 pt tall with 4x1 padding** (WARNING): egui's default `interact_size` and `button_padding` are untouched (no `style_mut` in `app.rs`). That's a hard target for a rider reaching from the bike, and it makes toolbars read as a wall of chips (`03-workouts.png`). Fix: a global style with `interact_size.y = 28`, `button_padding = (10, 5)`, `item_spacing = (8, 6)`.
6. **Body text is 13 pt** (WARNING): egui's default `TextStyle::Body`. Across the room from the screen (the rider is on the bike) most screens are hard to read. Fix: a type scale in the theme (Small 12, Body 15, Button 15, Heading 22, Monospace 14).
7. **Two zone palettes** (WARNING): the chart uses bright `zone_colors` (`theme.rs` `zone_colors`, `chart.rs:218`), the ride screen a darker set (`ride.rs:74-80`). Zone 3 is (0,200,100) in one and #1E6B3A in the other. Fix: one zone token set with a "fill" and a "background" shade per zone.
8. **Disabled actions often don't say why** (WARNING): "Save" on Uploads (`uploads.rs:345`), "Send to intervals.icu" on the planner and "Write it" in the builder are greyed at about 1.9:1 with no hover reason (`07-uploads.png`, `08-planner.png`, `11-builder.png`). Ride setup and the library do say why ("Connect the trainer first.").

---

## Detailed Findings

### Pillar 1: Copywriting (3/4)

Strong: copy is specific and says what to do next.
- Empty states: "No rides yet. Finished rides are saved in the data folder's rides/." (`ride_history.rs:62`); "No workouts yet. Import .mrc, .erg or .fit files…" (`workout_library.rs:271`); the sensor scan hint (`sensor_setup.rs:238-242`).
- Errors say what happened, for example "No trainer is connected, so only a free ride is possible." plus a Sensors button (`ride_setup.rs:72`).

Gaps:
- Context-free labels: "Save" (`settings.rs:337`, `uploads.rs:345`, `builder.rs:364`), "Apply" and "Fit" (`builder.rs:652`, `:674`), "Refresh" (`ride_history.rs:52`, `workout_library.rs:200`), "Upload" (`upload_status.rs:118`). On Uploads, "Save" sits under the Strava Client ID, so it reads as "save the ID" although it saves both service switches.
- Generic tagline: "Indoor Cycling Training" under a 48 pt title that repeats the window bar's "Indoor Ride" (`home.rs:45-47`).
- Placeholder identity: the top bar greets "Cyclist", the default name (`storage/settings.rs:428`).
- The same keychain sentence shows twice on Uploads ("What the keychain holds couldn't be read.", `uploads.rs:365`), once per section, each above its own red error (`07-uploads.png`).
- Developer vocabulary in rider-facing text: "ai.model in settings.toml", "edit [keys] in settings.toml, then restart" (`06-settings.png`); the full `.fit` path on the ride summary (`12-ride-summary.png`).
- The broken ride row in History shows "?" as its date, with the raw parser message "parser error: requires 96 more bytes" (`05-history.png`).

### Pillar 2: Visuals (2/4)

- **Ride screen (strong).** One clear focal point: three huge numbers, the zone background, plain labels, the cue line, then the buttons (`13-ride-2026-12-15.png`). Paused turns the background neutral and adds a yellow PAUSED (`14-ride-paused…`). The one flaw is that the giant numbers are bold Hack monospace while every label is Ubuntu Light, which looks like two products.
- **Home.** Big title, then three equal buttons, then four smaller equal buttons; nothing says "start here" (`01-home.png`). The hovered button gains a light border, the only visible state change.
- **Work screens** (Workouts, Ride setup, Uploads, Settings, Planner) are left-aligned text columns with small chip buttons. Section titles ("Fixed power", "Gears") are body-size, regular weight, so sections don't separate (`02-ride-setup.png`). Five equal toolbar buttons sit beside the "Workouts" title (`03-workouts.png`).
- The workout detail mixes proportional text, a bold monospace zone table and a monospace step list (`10-workout-detail.png`, `workout_library.rs:621-626`).
- The status bar always shows the full data-folder path (`app.rs:1697`), which is long and grey but always present.
- Icons: only the "⬅" glyph on Back. No icon-only buttons, so no unlabeled icons.

### Pillar 3: Color (2/4)

**Tokens exist but leak.** `theme.rs` defines a dark and a light set (background, panel, card, 3 text levels, accent, success, warning, error, border), but no file outside `theme.rs` uses `DarkTheme::` or `LightTheme::`: screens copy the values instead.

| Hard-coded colour | Where | Should be |
|---|---|---|
| `ERROR_RED` 234,67,53 | `workout_library.rs:89`, `ride_setup.rs:20`, `data_folder.rs:59` | `DarkTheme::ERROR` (same value, copied) |
| `WARNING_AMBER` 251,188,4 | `workout_library.rs:90`, `sensor_setup.rs:258-259` | `DarkTheme::WARNING` (copied; wrong on light) |
| 52,168,83 | `sensor_setup.rs:257` | `SUCCESS` |
| `Color32::GRAY` | `sensor_setup.rs:260` | text-secondary |
| 0x3cb371 | `upload_status.rs:131` | `SUCCESS` (2.7:1 on white) |
| egui `error_fg_color` (pure red) | `uploads.rs:308,356,526`, `ride_history.rs:58`, `upload_status.rs:132` | `ERROR` |
| 7 zone backgrounds, NEUTRAL, TEXT, ERROR_TEXT, WARNING_TEXT | `ride.rs:74-86` | zone and ride tokens |

So "error" is three different reds on screen at once (`06-settings.png` shows egui's red; `03-workouts.png` shows 234,67,53), and the light theme inherits dark-theme amber and green.

**Contrast (computed with the WCAG formula):**

| Pair | Ratio | AA (4.5 text) |
|---|---|---|
| Amber 251,188,4 on light panel | 1.71 | fail |
| Error red 234,67,53 on light panel | 3.92 | fail |
| Error red on dark panel | 4.31 | fail (just) |
| Upload "good" green 0x3cb371 on light | 2.67 | fail |
| `TEXT_MUTED` dark 100,100,110 on panel | 2.89 | fail (token defined, unused) |
| `TEXT_MUTED` light 144 on white | 3.17 | fail |
| Disabled button text, dark (sampled) | about 1.9 | exempt, but unreadable |
| White on ride zone 4 #8A6D00 | 4.92 | pass |
| White on ride zone 1 #4A4F57 | 8.24 | pass |

The existing test `theme.rs` `text_is_readable_in_both_themes` checks only body, strong, weak and button text against 3:1, not status colours or 4.5:1.

**60/30/10.** Dark grey dominates, mid grey secondary; the accent (blue 66,133,244) appears only on selection, the planner's week toggle and one link, so there's no accent on primary actions at all. Colour is under-used, not over-used.

**Chart.** Zone 3 (0,200,100) next to zone 4 (255,200,0) is 1.43:1. Adjacent bars are separated by hue and height, which works for most people, but red/green colour-blind riders see zone 3 and 4 as similar. Heights carry the meaning, so this is a WARNING.

### Pillar 4: Typography (2/4)

- No type scale is set: `TextStyle` sizes are egui defaults (Body and Button 13, Heading 18, Monospace 13, Small 9).
- Explicit sizes on top: 48 (`home.rs:45`), 20 (x3, Home buttons), 18 (tagline), 16 (x5, Home small buttons, banner), and on the ride screen sizes computed from the window (`ride.rs`, 23 `size`/`FontId` uses). That's 7 fixed sizes plus a computed set.
- Weights: Ubuntu Light everywhere, "strong" for emphasis, and bold monospace in the zone table and ride numbers. Two families, effectively three weights.
- Page titles (Heading 18) are barely larger than the window title (about 18) and the same as section headings, so "Settings" and "Claude API key" look equal (`06-settings.png`).
- Text scaling: egui's built-in Cmd +/- zoom is on (eframe default), so the rider can enlarge everything. That's a pass for resize, though nothing tells the rider about it.

### Pillar 5: Spacing (3/4)

- `add_space` values: 8 (x32), 16 (x17), 12 (x10), 24 (x4), 4 (x3), 40 (x2), 20 (x2), 6, 36 and one computed centring value. Mostly a 4-pt rhythm; 6, 20 and 36 are outliers.
- No global `Spacing`: `item_spacing` 8x3, `button_padding` 4x1, `interact_size` 40x18 are egui defaults. Rows of 18 pt chips touch visually (`02-ride-setup.png`: "120 W" and "Ride in ERG").
- Screen content starts 8 pt from the window edge (CentralPanel default) on a 1280-wide window, with long lines running to 1250 px (`04-sensors.png`, `07-uploads.png`). No max reading width.
- Tables (History, Workouts, Planner) align well and use zebra striping in the planner only.

### Pillar 6: Experience design (3/4)

State coverage:

| View | Loading | Empty | Error | Disabled reason |
|---|---|---|---|---|
| Workouts | spinner "Looking for workout files…" (`workout_library.rs:345`) | yes (`:271`) | inline per file and per load | yes ("Connect the trainer first.") |
| Today's planned workout | spinner "looking…" (`:296`) | n/a | inline red + "Look again" | — |
| History | — (synchronous) | yes (`ride_history.rs:62`) | per-row message | — |
| Sensors | scanning state | yes, with fix steps | yes | — |
| Uploads | spinners for every key job (`uploads.rs:396-502`) | "No key saved yet." | inline | **no** (Save, Remove key, Connect Strava explained only by a line below) |
| Planner | — | — | inline red | **no** ("Send to intervals.icu") |
| Builder | AI "writing" state | "No steps yet…" | inline | **no** ("Write it", "Save" beside the name) |
| Ride | waiting, paused, link lost, ended | n/a | message list | keys that don't apply do nothing |

Other:
- Destructive actions: ending a ride takes two presses (`ride.rs`), leaving the builder with changes asks first (`builder.rs:406`). Good.
- Settings has no Back, unlike every other screen (`settings.rs:258`); its two save models (Save/Cancel for the form, separate "Save key" for the Claude key) sit on one page.
- Optional heart-rate fields are a bare checkbox beside the label, with the number appearing only once ticked (`settings.rs:437-446`, `06-settings.png`), so "Max heart rate ☐" reads as a yes/no setting.
- Keyboard: egui gives Tab focus traversal and a focus ring; the ride screen has its own key map.
- Screen reader: AccessKit is compiled in, so VoiceOver sees buttons and labels, but none of the 18 text fields is linked to its label (`labelled_by` is used 0 times), so VoiceOver reads them by hint text or not at all.

### Needs human review
- Whether the ride screen's zone-coloured full-screen background is the look you want (it works, and is the app's signature).
- Brand: the app has no logo, icon or accent use; whether it should feel like a tool (current) or a product.

---

## Files Audited
`src/app.rs` (shell, top bar, status bar), `src/ui/theme.rs`, `src/ui/chart.rs`, `src/ui/upload_status.rs`, `src/ui/format.rs`, `src/ui/keys.rs`, `src/ui/screens/{home, ride_setup, ride, ride_summary, ride_history, workout_library, builder, planner, sensor_setup, settings, uploads, data_folder}.rs`, and the screenshots `.ui-review/01-18*.png`.
