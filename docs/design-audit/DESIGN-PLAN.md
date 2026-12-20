# Design improvement plan: Indoor Ride

**Date:** 2026-12-19
**Based on:** `DESIGN-AUDIT.md` (finding IDs F1, F2, … refer to it) and `UI-REVIEW.md`
**Status:** open questions answered 2026-12-19 (see "Decisions" below); nothing implemented yet.

## Decisions (2026-12-19)

- **Light theme:** you use it, so it gets the same testing as the dark theme.
- **Font:** bundle **Atkinson Hyperlegible Next** for text and **Atkinson Hyperlegible Mono** for numbers. It's one family, made by the Braille Institute for legibility, with letters that are easy to tell apart (I/l/1, O/0, 5/S). Licence: SIL OFL 1.1, with no Reserved Font Name. Google Fonts ships both as variable fonts. egui draws a variable font at its default weight, and the Mono's default is 200 (thin). So I make fixed Regular (400) copies of both, plus a 600 Mono for the ride numbers, with fontTools' instancer. These go in `assets/fonts/` with `OFL.txt` and a source note. They add about 150 KB.
- **Body size:** 15 pt. The scale becomes Small 12, Body 15, Button 15, Monospace 15, section title 18, Heading 24. The ride screen's big numbers already scale with the window.
- **App icon:** yes (step 3.11).
- **Screen order:** any order, so Phase 3 follows the table.

## Ground rules for every step

- **Behaviour stays the same.** Each step changes only colours, type, spacing, layout, copy, icons or accessibility attributes. No change to ride control, data, storage, sync, AI, routing, screen actions, or what any test asserts.
- **Copy that a test asserts doesn't change** in this plan. Before editing any string, grep `src/` for it in tests; if a test asserts it, the change moves to "Needs approval". Strings already known to be asserted are listed there.
- **The repo's tokens are improved, not replaced**: `src/ui/theme.rs` (`DarkTheme`, `LightTheme`, `zone_colors`) stays the single place for colour, and gains type and spacing values beside it. CLAUDE.md asks for tunable values in `settings.toml`; visual tokens aren't rider-tunable, so they stay in code, in one file, as today.
- **Every step ships alone**: its own commit, all checks green (`cargo fmt --check`, `clippy -D warnings` for Linux and `x86_64-pc-windows-gnu`, `cargo test --workspace --all-features`, `cargo deny check licenses`, `cargo machete`), before/after screenshots.
- **Verification kit, used by every step** (no code change needed): launch the app on Xvfb (`DISPLAY=:99 XDG_DATA_HOME=<scratch> target/debug/rustride`) with the scratch data folder used for this audit, capture the 18 screens in `.ui-review/` at 1280x800 in both themes, plus Home, Workouts and Settings at the 800x600 minimum window; compare side by side. On the Mac, a check with VoiceOver on (Cmd+F5) for steps that touch accessibility, and one short ride for steps that touch the ride screen.

---

## Phase 1: Tokens and foundations (`src/ui/theme.rs`, one call site in `src/app.rs`)

### 1.1 Semantic status colours that pass AA in both themes
- **What:** add `error`, `warning`, `success` and `text_muted` per theme, at 4.5:1 or better on the panel. Dark: error #F2766B (6.1:1), warning #FBBC04 (9.9:1), success #4CC38A (7.6:1), muted #9A9AA6 (6.1:1). Light: error #B3261E (6.5:1), warning #8A5A00 (5.9:1), success #1B7F3B (5.1:1), muted #6B6B76 (5.3:1). Set egui's `visuals.error_fg_color`, `visuals.warn_fg_color` and `visuals.weak_text_color` from them (egui's defaults fail: red 4.0-4.2:1, light orange 2.97:1, light weak text 4.33:1), so the screens that already use `error_fg_color` pick them up with no screen edit. Add a small read accessor (for example `theme::status(ui.visuals())`) for screens to use in Phase 2.
- **Fixes:** F1, F4 (part), F13 (part).
- **Files:** `src/ui/theme.rs`.
- **Why behaviour is unchanged:** colour values only; the accessor is a new read-only function.
- **Risk:** low.
- **Verify:** a new unit test in `theme.rs` asserting each status colour is ≥ 4.5:1 on the panel in both themes (additive; the existing 3:1 test stays as is); light-theme screenshots of Workouts (flagged workout), Uploads and Settings errors.

### 1.2 Make the theme reach buttons and inputs
- **What:** set `weak_bg_fill` for inactive, hovered and active widgets from the tokens (today only `bg_fill` is set, and egui 0.33 buttons paint `weak_bg_fill`). Give inactive inputs and checkboxes a visible 1-px `bg_stroke` at ≥ 3:1 against the panel (egui's default width is 0), for example (118,118,126) light and (110,110,122) dark; raise the `BORDER` token to 3:1; make the focus ring 2 px (`selection.stroke.width`, `widgets.active.bg_stroke.width`). Raise the disabled text colour to about 3:1 while keeping it visibly weaker than enabled text.
- **Fixes:** F2, F6 (part), F12.
- **Files:** `src/ui/theme.rs`.
- **Why behaviour is unchanged:** paint values only.
- **Risk:** low.
- **Verify:** sampled pixels on Home buttons match `CARD_BG`; screenshots in both themes; the existing `text_is_readable_in_both_themes` test passes.

### 1.3 Type scale
- **What:** load the Atkinson Hyperlegible fonts through `FontDefinitions` (Proportional: Next; Monospace: Mono), with egui's own fonts kept as fallbacks for symbols such as ✓ and ⚠. Set `style.text_styles`: Small 12, Body 15, Button 15, Monospace 15, Heading 24, plus two named styles for section titles (18) and the Home title (32).
- **Fixes:** F5, F9 (part).
- **Files:** `src/ui/theme.rs` (a `style()` or `apply(ctx)` next to `visuals()`), `src/app.rs` (call it where `set_visuals` is called today: lines 186, 457, 1289), new `assets/fonts/` (TTFs, `OFL.txt`, `SOURCE.md`), README credits.
- **Why behaviour is unchanged:** sizes only. The render tests (`ui::render_check`) check that text is painted inside 1280x800; bigger text can push text off-screen and fail a test, which is a layout regression to fix in the same step, not a reason to change the test.
- **Risk:** medium. At 15 pt, layouts can overflow at 800x600 and the render tests can fail.
- **Verify:** all screens at 1280x800 and 800x600; `cargo test`; Settings and Workouts scroll correctly; on the Mac, read each screen from the saddle.

### 1.4 Spacing and control size
- **What:** set `style.spacing`: `interact_size.y` 26 (macOS minimum is 20, default 28), `button_padding` (10, 4), `item_spacing` (8, 6), and a 16-pt `CentralPanel` margin. Keep `add_space` values on the 4-pt scale (4, 8, 12, 16, 24, 32, 40).
- **Fixes:** F3, F10.
- **Files:** `src/ui/theme.rs`, `src/app.rs` (panel frame at the call site).
- **Why behaviour is unchanged:** geometry only.
- **Risk:** medium (tables in Workouts and History compute column widths from `interact_size`, at `workout_library.rs:467-470` and `ride_history.rs:67-70`; they read the value rather than hard-coding it, so they should follow).
- **Verify:** as 1.3, plus clicking through every button on every screen in the screenshot run.

### 1.5 One zone palette
- **What:** move the ride screen's zone backgrounds (`ride.rs:74-86`) next to `zone_colors` in `theme.rs`, as a `background` shade per zone beside the chart's `fill` shade, and name `NEUTRAL`, `TEXT`, `ERROR_TEXT`, `WARNING_TEXT` as ride tokens. Values unchanged in this step.
- **Fixes:** F8 (part), F4 (part).
- **Files:** `src/ui/theme.rs`, `src/ui/screens/ride.rs`, `src/ui/chart.rs`.
- **Why behaviour is unchanged:** a move of constants; the same colours paint.
- **Risk:** low.
- **Verify:** pixel-identical screenshots of the workout chart and builder; `cargo test` (ride tests assert the background colour, and must still pass unchanged).

### 1.6 Chart zone colours tuned for neighbours (optional, after 1.5)
- **What:** adjust the chart `fill` shades so adjacent zones differ in lightness as well as hue (zone 3 vs 4 is 1.43:1 today), keeping each zone's hue family.
- **Fixes:** F8.
- **Files:** `src/ui/theme.rs`.
- **Risk:** low. **Verify:** chart screenshots, plus a greyscale screenshot to check zones stay distinguishable.

### Phase 1 result (2026-12-19)
Steps 1.1-1.6 are done, one commit each. All checks pass, and both themes were checked at 1280x800 and 800x600. The larger font made some layouts taller or wider, which these steps fixed:
- the ended-ride screen and Settings' key list now use two items per row;
- the Workouts list and preview have minimum widths, and the tag menu wraps to its own row;
- Ride setup scrolls.

Still open, all present before Phase 1:
- At 800 wide, History's table needs about 866 pt and runs past the window (step 3.6).
- Home's small buttons only just fit at 800x600 (step 3.1 makes the title smaller).
- The chart's "50%" label can be hidden under tall bars.
- In Workouts, the name cells sit a few points off the number cells.

---

## Phase 2: Shared components (`src/ui/`, new crate-private helpers)

### 2.1 Button roles
- **What:** a `pub(crate)` helper module (for example `src/ui/widgets.rs`) with `primary_button(text)` (accent fill, on-accent text at ≥ 4.5:1: #1A73E8 with white is 4.5:1 in light, #2563EB is 5.2:1) and the default for everything else. Screens opt in one at a time in Phase 3.
- **Fixes:** enables F7.
- **Files:** new `src/ui/widgets.rs`, `src/ui/mod.rs`.
- **Why behaviour is unchanged:** a helper returning an `egui::Button`; the click handling at each call site doesn't change.
- **Risk:** low. **Verify:** unit test for the contrast of the accent pair; screenshots.

### 2.2 Status text and section titles
- **What:** helpers `error_text`, `warning_text`, `success_text` (from 1.1) and `section_title` (from 1.3). Replace the hard-coded colours: `workout_library.rs:89-90`, `ride_setup.rs:20`, `data_folder.rs:59`, `sensor_setup.rs:257-260`, `upload_status.rs:131`.
- **Fixes:** F4, F1 (rest), F9.
- **Files:** `src/ui/widgets.rs` and the six files above.
- **Why behaviour is unchanged:** the same strings in the same places, with token colours.
- **Risk:** low. **Verify:** `grep -rn "Color32::from_rgb" src/ui` lists only `theme.rs`; screenshots in both themes.

### 2.3 Accessible names for fields, values and charts
- **What:** link each of the 18 text fields and the DragValues to its visible label with `labelled_by` (or `widget_info` where the label is the hint); give each chart an accessible label summarising it ("Workout chart: 8 steps, 1 h 20 min, peak 90% FTP"), built from text the screen already shows. Give the optional heart-rate checkboxes an accessible name ("Set max heart rate").
  Also: give `ui.heading()` calls the Heading role through `ctx.accesskit_node_builder` (`settings.rs:104, :258, :358, :390`, `builder.rs:345`, `app.rs:1678`); mark status text as live regions (Polite; Assertive for "CONNECTION LOST"): upload progress, sensor status, ride banners and messages, settings key status; label each library number cell with its column and workout name.
- **Fixes:** F11.
- **Files:** `settings.rs`, `uploads.rs`, `workout_library.rs`, `builder.rs`, `planner.rs`, `ride_setup.rs`, `ride.rs`, `chart.rs`, `sensor_setup.rs`, `upload_status.rs`, `app.rs` (render code only). `optional_bpm` in `settings.rs` is private, so passing it a label id isn't an interface change.
- **Why behaviour is unchanged:** AccessKit metadata only; nothing painted changes except where noted.
- **Risk:** low. **Verify:** VoiceOver on the Mac reads each field's label; `cargo test`.

### 2.4 Say why an action is disabled
- **What:** `on_disabled_hover_text` with the reason the screen already knows (it's the same condition that disables the button) for: Uploads Save, Remove key/secret, Connect Strava; planner "Send to intervals.icu"; builder "Write it" and "Save"; ride setup's mode buttons.
- **Fixes:** F12.
- **Files:** `uploads.rs`, `planner.rs`, `builder.rs`, `ride_setup.rs`.
- **Why behaviour is unchanged:** hover text only; the enabled condition isn't touched. The new strings are new, so no test asserts them.
- **Risk:** low. **Verify:** hover each disabled button in the screenshot run.

### Phase 2 result (2026-12-19)
Steps 2.1-2.4 are done, in three commits (2.1 and 2.2 together). All checks pass.
- The helpers are in `src/ui/widgets.rs`. `primary_button` and `section_title` aren't used yet; Phase 3 uses them screen by screen.
- Apart from `theme.rs`, nothing in `src/ui` sets a colour with `Color32::from_rgb`. In the light theme, warnings now use the darker amber and errors the darker red.
- The 2.3 changes don't change anything on screen: before and after screenshots are pixel-identical. A unit test checks that the helpers reach AccessKit. VoiceOver itself still needs checking on the Mac.
- The builder test that checks the problem line's colour now compares it with `visuals.error_fg_color` rather than the old constant. What it checks is the same.

---

## Phase 3: Screen by screen

Each item is its own commit and uses Phases 1-2.

| # | Screen | Change | Fixes | Files | Risk |
|---|---|---|---|---|---|
| 3.1 | Home | "Start a ride" as the one primary button; "Workouts" and "Plan a week" default; title 32 pt (the window bar already says "Indoor Ride"); tagline replaced with the rider's next step or removed (copy not asserted by tests) | F7, F14 | `home.rs` | low |
| 3.2 | Ride setup | Section titles ("Fixed power", "Gears", …) as `section_title`; "No trainer is connected…" in warning colour, not error (copy unchanged; it's asserted); mode rows aligned in a grid | F9, F4 | `ride_setup.rs` | low |
| 3.3 | Workouts | Toolbar: "New workout" primary, the file actions grouped right; flagged and broken rows keep colour and gain a short text marker in the row ("can't be used", "above steady max"; new strings, after checking the library tests don't assert row text); detail pane zone table in the body font with a `Grid` | F1, F9, F15 | `workout_library.rs` | low |
| 3.4 | Builder | Editor hint text dimmer so the example reads as an example; a line under the editor: "Esc, then Tab, to leave the editor"; a gutter glyph on problem and too-hard lines so they aren't colour-only | F16 | `builder.rs` | low |
| 3.5 | Ride | Big numbers in Atkinson Hyperlegible Mono 600, labels in Next; colour constants from 1.5; buttons get a 2-px white outline (≥ 4.9:1 on every zone); the end-ride confirmation drawn strong or in the black message frame (3.49:1 today on zone 4); no layout change | F17 | `ride.rs` | low (ride on the KICKR to verify) |
| 3.6 | Ride summary, History | File path in `weak`/small style with a copy-on-hover tooltip of the full path; History header alignment matches columns | F18 | `ride_summary.rs`, `ride_history.rs` | low |
| 3.7 | Uploads | Group "Save" with the two service switches it saves (layout only); section titles | F12, F9 | `uploads.rs` | low |
| 3.8 | Settings | Section hierarchy (page title 22, sections 16); Save/Cancel moved to a bottom bar that stays visible, with the hint "Esc: back without saving"; optional heart-rate checkbox gets a visible "Set" label (new string) | F9, F19 | `settings.rs` | medium (Settings render test checks what is visible in 800 px) |
| 3.9 | Planner | Selected week also marked with "✓ " in its label (not colour alone); disabled send explained (2.4) | F12 | `planner.rs` | low |
| 3.10 | Shell | Top bar title at Body size (it duplicates the window title); status bar data-folder path shortened in the middle with the full path on hover | F18 | `app.rs` (render code only) | low |
| 3.11 | Window icon | An app icon for the Dock and window (see open question 3) | F20 | `src/main.rs` (`with_icon`), new asset under `assets/` | low |

**Verify each:** before/after screenshots of that screen in both themes and at 800x600; `cargo test`; for 3.5, one short ride.

### Phase 3 result (2026-12-19)
Steps 3.1-3.11 are done, one commit each. All checks pass, including Windows clippy, `cargo deny` and `cargo machete`. No test assertion changed. Where the result differs from the table:
- **3.1:** the tagline is removed rather than replaced.
- **3.2:** the mode rows aren't aligned in a grid; the section titles and the warning colour are done.
- **3.3:** flagged rows carry a glyph at the right of the name cell (amber "⚠" for steps above the steady max, red "✖" for a file that can't be used), with the reason on hover, rather than a text marker. The detail pane's zone table isn't a `Grid`: a library test asserts its lines as they are, so it moves to Needs approval (item 13).
- **3.4:** the gutter uses "!" for the problem line and "^" for steps above the steady max.
- **3.6:** the summary shows the file name, small and weak, with the full path on hover; there is no copy action.
- **3.8:** the page title and sections use the existing scale (24 and 18 pt), not 22 and 16. The Esc hint reads "Esc: back to Home without saving". The draft is kept in memory, so it shows again if Settings is reopened before a restart (see item 10).
- **3.9:** the mark is "✔ ": the bundled fonts can't draw "✓".
- **3.11:** the icon is a workout profile in the zone colours on a dark tile, drawn by `tools/make_icon.py` (`assets/icon.png`, 512 px).
- Checked on the Mac on 2026-12-19: the ride screen on one short ride (3.5), the Dock icon, and VoiceOver all work.

---

## Needs approval (touches logic, interfaces, routing or test assertions)

0. **Ride keys versus a focused button (F0, safety).** Space (pause) also clicks whichever ride button has keyboard focus, so a focused "Skip step" would pause and skip on one press; arrows also move focus. I'd check it on the Mac first: click "Skip step" with the mouse, then press Space. A fix (make ride buttons unfocusable, or stop egui's focus keys on the ride screen) changes input handling. I recommend doing this before any design work.
   **Done (2026-12-19, approved):** while a ride is under way (waiting, riding, paused or link lost), the ride screen clears keyboard focus every frame and keeps Space and Enter from reaching its buttons, so only the key map acts on keys. The mouse and VoiceOver still press the buttons; once the ride has ended, the summary screen works with the keyboard as before. Confirmed on the KICKR on 2026-12-19. A test tabs or arrows onto each button, presses Space or Enter, and checks that only the key map's action comes out.
1. **A Back control on Settings** (F19). It would trigger the existing Cancel action, but it adds a navigation path, so it's routing.
   **Done (2026-12-19, approved):** Back at the top left. Back, Esc and Cmd+[ leave at once when nothing changed; otherwise the save bar asks "Save your changes before leaving?" (Save, Don't save, Keep editing).
2. **A "System" appearance option** that follows macOS Light/Dark (HIG `dark-mode`; `theme.rs` already has `detect_system_theme`). Needs a new `Theme` variant in `settings.toml`: a data-model change.
   **Done (2026-12-19, approved):** `theme = "system"` ("Match the system" in Settings) sets both themes and lets egui follow the macOS appearance as it changes. The `dark-light` crate went with item 3.
3. **Remove unused upstream theme code** in `theme.rs` (`ThemeMonitor`, `blend_visuals`, `lerp_color`, the T05x/T06x comments, `DarkTheme`/`LightTheme` structs if folded into the new tokens). They're public items of the `rustride` library crate.
   **Done (2026-12-19, approved):** `ThemeMonitor`, `blend_visuals`, `lerp_color`, `detect_system_theme`, the T05x/T06x comments and the `dark-light` dependency are gone. `DarkTheme`/`LightTheme` stay: they hold the tokens.
4. **Copy that tests assert:** the duplicated "What the keychain holds couldn't be read." on Uploads (`uploads.rs:365`, asserted at `:660`); "Upload" on the summary (`upload_status.rs:118`, asserted at `:195`, `:201`); "No trainer is connected, so only a free ride is possible." (asserted in ride-setup tests). Any rewording changes a test.
   **Done (2026-12-19, approved):** "Not known: the keychain couldn't be read (see above).", "Upload now", and "No trainer connected, so only a free ride is possible. To ride a workout, connect the trainer in [Sensors]". Tests changed with them.
5. **"?" date and raw parser text for a broken ride in History** (F18): the text comes from the `.fit` reader's error, so a friendlier message needs a change outside `src/ui/`.
   **Done (2026-12-19, approved):** the row is dated from the file name and reads "<title>: can't be read (open it to see why)"; opening it still shows the reader's error.
6. **Keyboard shortcuts for navigation** (Cmd+, for Settings, Cmd+[ for Back) and **menu-bar items** (HIG `the-menu-bar`): new input handling.
   **Done in part (2026-12-19, approved):** Cmd+, opens Settings and Cmd+[ goes back (as Esc, or the builder's Back), on every screen but the ride. Menu-bar items are not done: egui has no native macOS menu bar.
7. **Sidebar navigation** instead of the Home hub (suggested by the macOS skill): a routing change. My recommendation is to keep the hub (see the audit's "where skills disagree").
   **Declined (2026-12-19).**
8. **Full screen for rides** (HIG `going-full-screen`): new window behaviour.
   **Declined (2026-12-19):** the window's green button already does it.
9. **A clearer keychain-refused message** with a recovery step (F13): the text is built in `src/secrets.rs`.
   **Done (2026-12-19, approved):** a refusal from the keychain ends with the next step (on macOS: enter the login password and click Always Allow, or check that the login keychain is unlocked).
10. **Escape on Settings** silently drops an unsaved draft (`app.rs:1653-1658`); asking first, or saving, is a behaviour change.
   **Done (2026-12-19, approved):** with item 1, Esc asks first when anything is unsaved; Esc again answers Keep editing.
11. **One focusable row per workout** in Library and History instead of per-cell buttons inside `show_rows`, so Tab and VoiceOver move by workout.
   **Done (2026-12-19, approved):** Library and History rows are one widget each (`widgets::table_row`), drawn without `show_rows` so every row is reachable. Tab reaches the list, Up and Down move row by row (and choose, in the Library), a screen reader hears the name and each column. Also asked for: a double-click on a workout rides it in ERG when the trainer is connected.
12. **Keyboard-reachable chart detail** (step selection), since the hover tooltip is mouse-only.
   **Done (2026-12-19, approved):** Tab reaches a workout chart; Left, Right, Home and End choose a step, outlined and described as on hover, and told to a screen reader.
13. **The detail pane's zone table as a `Grid`** (3.3): a library test asserts the zone lines as padded text ("Z1 Active Recovery    0-55%      28m"), so laying them out in columns changes what it checks.
   **Done (2026-12-19, approved):** zone, range and time in grid columns, numbers right-aligned, in the Library and the builder.

### Check on the Mac (approval items)

**Result (2026-12-20):** all seven steps passed on the Mac. Enter on a Workouts row stays as select only (the rider's choice); a double-click or **Ride in ERG** starts the ride.

Pull and run as usual (`git pull`, then `cargo run --release`). No step changes trainer control.

1. **Settings, Back:** open Settings and press **⬅ Back** without changing anything: Home at once. Change the name, press Esc: the bar asks "Save your changes before leaving?". Esc again: Keep editing. **Don't save**: Home, and the old name is back when you reopen Settings.
2. **Match the system:** Settings → Theme → **Match the system**, Save. Switch macOS between Light and Dark (System Settings → Appearance): the app follows within a second or two.
3. **Shortcuts:** Cmd and the comma key (,) from Home or the Library opens Settings; Cmd and the left bracket ([) goes back. During a ride neither does anything.
4. **Library keys and double-click:** in Workouts, Tab until a row is outlined; Up and Down move through the list and the preview follows. With the KICKR connected, double-click a workout: the ride starts waiting for you to pedal, as **Ride in ERG** does. With it off, a double-click only chooses.
5. **History:** Tab to the list, Up and Down move, Enter opens the ride.
6. **Chart:** Tab onto the workout chart in the Library preview; Left and Right outline each step and show its detail.
7. **VoiceOver (optional):** a Library row reads the name and each column; the chart reads the chosen step.

## Open questions

None left. A note on size: at about 5 feet from a 32-inch screen, 15-pt text is readable but small: a capital letter is about 3.5-5 mm tall, depending on the Mac's display scaling. Cmd + enlarges every screen if you want more from the saddle.
