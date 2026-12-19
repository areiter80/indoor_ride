# Design audit: Indoor Ride

**Date:** 2026-12-19
**App:** Indoor Ride (a fork of RustRide): a native Rust desktop app, egui/eframe 0.33 (wgpu), ridden on macOS.
**Evidence:** 18 screenshots in `.ui-review/` (gitignored), captured from the real app on Xvfb at 1280x800 with a synthetic data folder (dark theme, plus three in light). The ride screen captures (13-15) are reused from Phase 4 testing on 2026-12-15, since a ride needs a trainer. The container has no keychain or Bluetooth, so keychain errors and "Bluetooth unavailable" appear in some captures; that's the environment, not a bug. Contrast numbers are computed from the RGB values in the code (WCAG relative-luminance formula), not sampled from screenshots.
**Baseline:** the repo's own tokens in `src/ui/theme.rs` (`DarkTheme`, `LightTheme`, `zone_colors`). There is no style guide or type and spacing scale; everything else is egui's defaults.

## Overall

**UI review score: 15/24** (Copywriting 3, Visuals 2, Color 2, Typography 2, Spacing 3, Experience 3). Details in `UI-REVIEW.md`.

The app is functional and honest: almost every data view has loading, empty and error states, errors say what happened, and the ride screen is glanceable from the bike. What holds it back is that egui's defaults were never tuned: 13-pt body text, 18-pt-high controls, a theme that doesn't reach buttons, and status colours chosen for the dark theme that fail badly in the light one.

## Skills used

| Skill | Used? | Notes |
|---|---|---|
| ui-quality:ui-review | Yes | Scored baseline, `UI-REVIEW.md` |
| ui-ux-pro-max | Yes | Style, palette and type searches. It has no egui stack; stack guidance below is my own, labelled as such |
| ui-quality:anti-ui-slop | Yes | Placeholder copy, missing states |
| frontend-design-pro:review | Yes, adapted | Written for HTML. Semantic HTML, skip links, `alt` and `prefers-reduced-motion` checks don't apply to egui; I mapped the rest (hierarchy, generic fonts, template layout, contrast) |
| apple-design:apple-design | Yes | HIG review. The plugin doesn't ship Apple's HIG pages, so citations name the page and heading but aren't checked against Apple's text. Numbers from the skill's `tokens.md` (Apple text): macOS text 13 pt default, 10 pt minimum; controls 28 pt default, 20 pt minimum |
| apple-platform-design:macos-design | Yes | Native-feel review against its `visual-design.md` and layout references |
| apple-platform-design:ios-hig-design-guide | **Skipped** | The app isn't on iOS |
| accessibility-specialist agent | Yes | WCAG 2.1 AA review; findings merged below (marked "a11y") |

## Findings, ranked by user impact

BLOCKER: breaks a task or fails WCAG AA on a screen the rider uses. WARNING: degrades quality without breaking a flow.

### BLOCKERS

**F0. Ride keys can also press a focused button (safety; fix needs approval).**
egui clicks the focused button when Space or Enter is pressed (egui 0.33 `context.rs:1336-1341`) and moves focus with the arrow keys. The ride's default key map uses Space for pause (`src/storage/settings.rs:537`) and arrows for intensity and shifting. If a ride button such as "Skip step" or "End ride" has keyboard focus (after Tab, and possibly after a mouse click), one Space press both pauses and presses that button. Not seen on the Mac yet; it should be checked on the bike before any design work. Any fix changes input handling, so it's listed under Needs approval in the plan, not in the plan's phases.
Sources: a11y (2.1.1, 2.4.3), verified in the egui source.

**F1. Status colours are unreadable in the light theme.**
Amber (251,188,4) is 1.71:1 on white; error red (234,67,53) is 3.92:1; the upload-done green 0x3cb371 is 2.67:1. All need 4.5:1 at this size (WCAG 1.4.3). egui's own defaults, which the theme doesn't override, also fail: `error_fg_color` (255,0,0) is 4.23:1 dark and 4.00:1 light (used at `settings.rs:142, :332, :393`, `planner.rs:219, :364`, `uploads.rs:308, :356, :526`, `ride_summary.rs:69`, `ride_history.rs:58`, `upload_status.rs:132`); light `warn_fg_color` (255,100,0) is 2.97:1 (`planner.rs:227`); light `.weak()` text is 4.33:1. On the ride screen the end-ride confirmation `WARNING_TEXT` #FFD54F is 3.49:1 on zone 4 (`ride.rs:86, :487`). Amber marks "too hard" workouts and warnings; red marks import errors and "No trainer is connected". In the dark theme the same amber is 9.9:1 and red 4.31:1 (just under).
Evidence: `src/ui/screens/workout_library.rs:89-90` (consts), used at `:225, :571, :626, :660`; `ride_setup.rs:20, :72-73`; `data_folder.rs:59`; `upload_status.rs:131`; screenshots `17-light-workouts.png`, `18-light-ride-setup.png`.
Sources: ui-review (Color), a11y (1.4.3), apple-design (Lens 1).

**F2. The theme doesn't reach buttons or inputs.**
`theme.rs:277-278` and `:305-306` set `bg_fill` only; egui 0.33 buttons paint `weak_bg_fill` (egui `button.rs:320`), so every button shows egui's grey instead of the theme's card colour. Inactive text fields have no visible border: the stroke width is 0 (egui `style.rs:1538`; the theme recolours it at `theme.rs:271, :301` but leaves it 0), and the field fill is 1.04:1 (light) and 1.10:1 (dark) on the panel (WCAG 1.4.11, non-text contrast 3:1). Checkboxes are 1.13:1 / 1.09:1 with no outline. On the ride screen, egui's grey buttons are 1.1-2.2:1 against the zone backgrounds (`ride.rs:738`). The focus ring is 1 px: it passes contrast but is hard to see from the bike.
Sources: ui-review (Visuals), a11y (1.4.11).

**F3. Controls are 18 pt high, below the macOS minimum.**
egui's default `interact_size.y` is 18 and `button_padding` (4,1); nothing overrides them (`src/app.rs` has no `style_mut`). macOS minimum is 20 pt, default 28 (apple-design `tokens.md`). Checkboxes, text fields, DragValues and toolbar buttons are small targets for a rider reaching from the bike.
Exceptions: Home's big buttons (280x60 and 100x44, `home.rs:56-90`).
Sources: apple-design (Critical), macos-design, a11y (2.5.5 is AAA; flagged as a WARNING there, BLOCKER here for the macOS minimum).

### WARNINGS

**F4. Colours are hard-coded outside the theme.**
`ride.rs:74-86` (seven zone backgrounds, NEUTRAL, ERROR_TEXT #ff8a80, WARNING_TEXT #ffd54f), `workout_library.rs:89-90`, `ride_setup.rs:20`, `sensor_setup.rs:257-260` (including `Color32::GRAY`), `upload_status.rs:131`, `data_folder.rs:59`. Meanwhile `DarkTheme::`/`LightTheme::` constants are used nowhere outside `theme.rs`.
Sources: ui-review (Color).

**F5. Text is small for viewing from the bike.**
Body and Button 13 pt, Small 9 pt (below the macOS 10-pt minimum), Heading 18 (egui defaults; no `text_styles` override). Most screens (Settings, Uploads, Workouts detail) are read at arm's length or further.
Sources: ui-review (Typography), apple-design, ui-ux-pro-max.

**F6. Disabled text is about 1.9:1 (dark) and 1.8:1 (light).**
WCAG exempts disabled controls, but here disabled buttons carry information (what you could do once set up).
Sources: a11y, ui-review.

**F7. Home has no primary action.**
"Start a ride", "Workouts" and "Plan a week" are three identical 280x60 buttons (`home.rs:56-90`); the title is 48 pt and the tagline "Indoor Cycling Training" (`home.rs:47`) says nothing the window title doesn't.
Sources: ui-review (Visuals), frontend-design-pro (template layout), anti-ui-slop.

**F8. Two zone palettes.**
The chart uses `theme::zone_colors` (`theme.rs:328`, `chart.rs:10, :218`); the ride screen uses its own darker set (`ride.rs:74-86`). Zone 3 vs zone 4 in the chart is 1.43:1 (green vs yellow), hard to tell apart for red-green colour-blind riders; zones are also shown by position and labels, so this isn't colour-only.
Sources: ui-review (Color), a11y (1.4.1, passes but weak), dataviz judgment.

**F9. Weak section hierarchy.**
Section titles in Settings, Ride setup and Uploads are body-size strong or `heading` at 18 (`settings.rs:104, :358, :390`), so screens read as one long list.
Sources: ui-review (Typography), macos-design.

**F10. Ad hoc spacing.**
`add_space` uses nine values (8×32, 16×17, 12×10, 24×4, 4×3, 40×2, 20×2, 6, 36). Most are on a 4-pt scale; 6, 20 and 36 aren't. No panel margin is set.
Sources: ui-review (Spacing).

**F11. Fields, values, headings and status changes have no accessible names or roles.**
`labelled_by` is used 0 times across 18 text fields; labels sit beside fields as separate widgets, so VoiceOver reads "text field" with no name. The workout chart is a painted shape with no text alternative (WCAG 1.1.1). The optional max-heart-rate checkbox is `checkbox(&mut enabled, "")` (`settings.rs:437-446`), a control with an empty name.
The DragValues are unlabelled too (`settings.rs:271, :287, :450`, `planner.rs:207, :267`, `ride_setup.rs:89, :112`, `builder.rs:648, :667`, `workout_library.rs:370`): VoiceOver reads only the number. `ui.heading()` gets no Heading role in egui 0.33, so screens have no heading structure (2.4.6). Library rows are separate buttons per cell, so VoiceOver hears "1h20m, button" without the workout's name. Nothing is a live region, so upload progress, sensor status, "PAUSED", "CONNECTION LOST" and ride messages change silently (4.1.3).
AccessKit is compiled in (eframe default features), so the fix is metadata only.
The empty-name checkbox and the unlabelled fields are BLOCKERS for a VoiceOver user; I rank the finding a WARNING here because you ride with sight, but it's the first accessibility fix in the plan.
Sources: a11y (1.1.1, 1.3.1, 4.1.2).

**F12. Disabled actions don't say why.**
Uploads "Save", planner "Send", builder "Write it": a disabled button with no hover text leaves the rider guessing.
Sources: ui-review (Experience), anti-ui-slop.

**F13. The keychain-refused message is raw.**
"the keychain refused: …" (`src/secrets.rs:78`) shows the OS error with no next step.
Sources: anti-ui-slop. Fix needs `secrets.rs`: Needs approval.

**F14. Placeholder copy.**
Default rider name "Cyclist" (`storage/settings.rs:428`) shows in the top bar; tagline as F7.
Sources: anti-ui-slop.

**F15. Flagged workouts rely on colour in the list.**
A too-hard workout's row is amber; the reason is only in the detail pane.
Sources: a11y (1.4.1), ui-review.

**F16. The builder's example looks like content.**
`builder.rs:519` puts a full example workout in the editor as hint text; at a glance it reads as a loaded workout.
The editor is a code editor (`builder.rs:515`): Tab types a tab, and only Escape leaves it, which nothing on screen says (2.1.2).
Sources: anti-ui-slop, a11y.

**F17. Ride screen mixes fonts.**
Big numbers are `.monospace().strong()` (`ride.rs:747`, Hack), labels are Ubuntu: two families on the one screen that's read most.
Sources: ui-review (Typography), apple-design (craft).

**F18. Long paths and raw error text.**
The status bar shows the full data-folder path (`app.rs:1697`), which truncates at 800 px. A broken ride in History shows "?" and the `.fit` reader's error.
Sources: ui-review, anti-ui-slop.

**F19. Settings has no visible Back.**
`settings.rs:258` shows a heading and Save/Cancel at the bottom (`:337-343`); every other screen has Back at the top left. Escape does go Home (`app.rs:1653-1658`), but nothing on screen says so, and Escape while typing a key drops the draft silently. I hit this while capturing: three screenshots in a row showed Settings until I found Cancel.
Sources: ui-review (Experience), apple-design (navigation), a11y. A Back button or an Escape change is navigation: Needs approval. An "Esc: back without saving" hint beside Cancel is copy and is in the plan.

**F20. No app icon.**
`src/main.rs:43-50` sets no icon, so the Dock shows eframe's default.
Sources: anti-ui-slop, macos-design.

### Other accessibility notes (from the agent)
- Use of colour (1.4.1): a broken workout is only red and an above-steady-max one only amber in the library list; the reason is in a tooltip (`workout_library.rs:654-666`). Builder problem lines are coloured only (`builder.rs:725-730`). The planner's selected week shows only by fill (`planner.rs:197`). Sensor states and the ride's zone colour pair colour with text, so they pass.
- Chart zones on the light chart background: Z3 2.13, Z4 1.49, Z5 2.42; neighbours 1.04-1.71:1.
- The chart's step detail is only in a hover tooltip (`chart.rs:414`), out of reach for keyboard and VoiceOver; the library's text list beside it covers the content.
- Library and History use `show_rows` (`workout_library.rs:494`, `ride_history.rs:67-70`), so off-screen rows can't be tabbed to, and each row has 6 tab stops.
- Text scaling: Cmd +/- zoom works (egui `zoom_with_keyboard`); at 200% the library's fixed columns and the data-folder screen (`data_folder.rs:47`, 560 pt) only just fit. Check with screenshots.
- Timing and motion: no time limits, no flashing; the ride clock is a real-time exception. Passes.

## Where the skills disagree, and what I chose

| Topic | Skill A | Skill B | Chosen | Why |
|---|---|---|---|---|
| Accent colour | ui-ux-pro-max: orange #F97316 (fitness palette) | macos-design: system blue #0A84FF / #007AFF | **Keep the existing blue** (`DarkTheme`/`LightTheme` accent), tuned so white text on it is ≥ 4.5:1 | Orange collides with zones 4-5 (yellow, orange) on the chart and ride screen; the repo already has blue |
| Fonts | ui-ux-pro-max: Fira Sans + Fira Code | macos-design / apple-design: the system font (SF) | **Open question.** Default: keep egui's Ubuntu + Hack | egui can't use SF through the OS. Bundling a font is a new asset and licence; your call |
| Style | ui-ux-pro-max: data-dense dashboard | apple-design: glanceable, one focal point | **Both, by screen.** Dense for Workouts, History and Planner; keep the big-number ride screen | They're used at different distances |
| Navigation | macos-design: sidebar | Current: Home hub with Back | **Keep the hub** (sidebar listed under Needs approval) | Routing is out of scope, and the hub suits a one-task-at-a-time rider |
| Appearance switch | apple-design: follow the system, no in-app switch | Current: Dark/Light setting | **Keep the setting; propose "System"** under Needs approval | Removing or adding a variant is a data-model change |
| Control height | macos-design: 28 pt | egui convention: 18-20 | **26 pt** | Above the 20-pt minimum, close to native, still fits the 800x600 window |

## Recommended style, palette and type

**Style:** a quiet, dark-first training tool. Neutral greys carry the frame; colour is spent only on power zones (the content) and status. One blue accent for the primary action.

**Palette** (contrast against each theme's panel, computed):

| Role | Dark | Ratio | Light | Ratio |
|---|---|---|---|---|
| Text muted | #9A9AA6 | 6.1 | #6B6B76 | 5.3 |
| Error | #F2766B | 6.1 | #B3261E | 6.5 |
| Warning | #FBBC04 | 9.9 | #8A5A00 | 5.9 |
| Success | #4CC38A | 7.6 | #1B7F3B | 5.1 |
| Accent (white text on it) | #2563EB | 5.2 | #1A73E8 | 4.5 |

Zone colours on the ride screen already pass with white text (zone 4 #8A6D00 is the lowest at 4.92:1); keep them.

**Type** (egui `TextStyle`; ui-ux-pro-max suggests 16-px base for the web, which is close to 14 pt in egui's points on a Retina Mac): Small 11, Body 14, Button 14, Monospace 13, Heading 22, section title 16 strong, ride numbers unchanged in size.

**Spacing:** 4-pt scale (4, 8, 12, 16, 24, 32, 40); `item_spacing` (8, 6); `button_padding` (10, 4); `interact_size.y` 26; panel margin 16.

**Stack guidance (my own; ui-ux-pro-max has no egui entry):** set all of this once in `theme.rs` through `ctx.set_style` / `Style::visuals`, `Style::text_styles` and `Style::spacing`; never call `RichText::color` with a literal in a screen; use `Response::labelled_by` and `widget_info` for AccessKit names; use `on_disabled_hover_text` for disabled reasons.

## What works (keep)

- Ride screen: big numbers, whole-screen zone colour, keyboard map, waiting and paused states. Readable from the saddle.
- State coverage: loading spinners (Uploads, Workouts' intervals.icu row), empty states (History, Workouts, Planner, Sensors "None yet."), inline errors, a confirm before leaving the builder with unsaved work.
- Bluetooth permission handled in two places (status bar plus the Sensors scan hint).
- No decoration: no gradients, blobs or badges.
