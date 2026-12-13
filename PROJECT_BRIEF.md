# Project Brief — Personal Indoor Trainer App

A personal replacement for PerfPRO Studio, built by forking VeloDrive
(https://github.com/babymastodon/velo-drive, MIT license) and customizing it.
Single user, single trainer. Not for distribution.

## Hardware and environment

| Item | Detail | Implication |
|---|---|---|
| Trainer | Wahoo KICKR 2018 (v4) | Bluetooth FTMS available on firmware v3.5.1+. Update firmware via the Wahoo app before Phase 0. |
| Drivetrain | Zwift Cog (single cog), old bike that stays on the trainer | ERG mode is unaffected. Outside ERG the rider is in one fixed gear, so **the app must provide virtual shifting itself** (the KICKR v4 cannot do Zwift virtual shifting). |
| Computers | Windows PC and Mac | Run as an installed Chrome app (PWA) on both. |
| Video | Watched on a separate TV | Ride screen shows numbers only, readable from across the room. No video, no overlay. |
| Controller | BikeControl on iPhone (paid, v7.4.0). No Zwift Click/Play yet, may buy later. | App is controlled by keyboard shortcuts; BikeControl acts as a Bluetooth keyboard. A future Click/Play plugs into BikeControl with no app changes. |
| Training log | intervals.icu | Push rides there; pull planned workouts from there. No need to rebuild deep analysis. |
| Workout library | TrainerRoad workouts in .mrc | .mrc is the primary format. |

## Formats

- **Import:** .mrc, .erg, .fit
- **Save (builder output):** .mrc
- **Ride history:** .fit (VeloDrive already does this)
- **Remove:** .zwo import/export entirely, and VeloDrive's bundled .zwo workouts
  (optionally convert them to .mrc once before deleting).
- .erg files store absolute watts. On import, convert to % FTP using the FTP in the
  file header. If the header has no FTP, ask the user which FTP to use.

## Features (in build order)

### Phase 0 — Fork and hardware check (half a day)
- Fork VeloDrive. Keep the MIT LICENSE file and copyright notice.
- Update KICKR firmware. Connect from Chrome on both Windows and Mac.
- Log the KICKR's FTMS Feature characteristic and record which control operations it
  supports (target power, simulation parameters, target resistance). Later phases
  depend on this list.
- Ride 10 minutes in ERG at a fixed wattage.
- Check whether intervals.icu's API accepts calls from the browser (CORS). Record
  the result; it decides whether Phase 6 needs the desktop shell (Phase 9).

### Phase 1 — Formats
- Delete .zwo support. Add .mrc and .erg importers that convert to VeloDrive's
  internal workout model. Add an .mrc writer.
- Unit tests against a folder of real TrainerRoad .mrc files (copy 10–20 into
  `tests/fixtures/`; these stay out of any public repo).
- Bulk-import the full TrainerRoad library. Report any files that fail to parse.

### Phase 2 — Library search
- For each workout, calculate at current FTP: duration, TSS, IF, NP (from the target
  profile using 30-second rolling average), and time in each zone.
- Auto-tag by zone mix (Recovery, Endurance, Tempo, Sweet Spot, Threshold, VO2, Anaerobic).
- Search and filter by duration range, TSS range, IF, and tag. Sort by any column.
- Store results in a cached index; recalculate everything when FTP changes.

### Phase 3 — Ride screen and control
- Big-numbers layout: power, target, interval time remaining, heart rate, cadence.
  Background color follows the current target zone.
- **ERG spiral protection:** if cadence stays below a threshold (default 60 rpm for
  3 s), switch to resistance mode until cadence recovers, then return to ERG.
- Keyboard shortcuts for everything a rider needs mid-ride: pause/resume, skip
  interval, intensity ±1%/±5%, shift up/down, mode switch. Document the key map so it
  can be loaded into BikeControl.

### Phase 4 — Workout builder (no AI)
- Text shorthand, modeled on intervals.icu's workout text, e.g.:
  ```
  Warmup
  - 10m ramp 50-75%
  Main Set 3x
  - 12m 92%
  - 4m 55%
  Cooldown
  - 8m ramp 65-45%
  ```
- Live chart preview and live TSS/IF/duration while typing. Save as .mrc.
- **Rescaling:** "fit to N minutes" (scale recoveries and endurance blocks first,
  keep key intervals) and "intensity ±N%". Pure math, no AI.

### Phase 5 — AI features (behind an on/off switch)
- Global setting **AI features: On/Off**. When Off, every AI control is hidden and
  the app makes no API calls. Everything else works normally.
- User's own Claude API key, stored locally only, never committed or logged.
- **AI builder:** plain-English request → Claude returns the Phase 4 shorthand →
  normal parser and preview → user edits or saves. The AI never writes .mrc directly.
- **Ride debrief summary:** two or three sentences on planned vs. actual.
- Model: start with `claude-haiku-5-5`; move to `claude-sonnet-5-5` only if quality
  is lacking. Browser calls need the `anthropic-dangerous-direct-browser-access: true`
  header.

### Phase 6 — intervals.icu sync
- API key and athlete ID in settings.
- Pull today's planned workout into the ride screen.
- Upload each finished .fit automatically (with a retry queue if offline).
- Use the current API docs at intervals.icu rather than assuming endpoints.

### Phase 7 — Virtual shifting and other modes
- Virtual gear table (configurable number of gears and ratios, relative to the
  physical Zwift Cog). Shift up/down from keyboard (and therefore BikeControl).
- Resistance mode and simulation (grade) mode use the virtual gear to scale what is
  sent to the KICKR. Use whichever FTMS operations Phase 0 confirmed.
- **Heart-rate-controlled rides:** hold a target HR by adjusting ERG watts slowly
  (small steps, at most one adjustment every 15–20 s, with a power ceiling).

### Phase 8 — Planning and fitness
- **Post-ride debrief (non-AI part):** compliance per interval, HR drift across
  repeated efforts, planned vs. actual chart.
- **FTP tracking:** suggest an FTP increase when ride data supports it; user approves.
- **Weekly planner:** given a TSS target and available days/durations, propose a week
  from the library. User approves before anything is scheduled.

### Phase 9 — Desktop shell (only if needed)
VeloDrive already has a Tauri shell. Build it for Windows/Mac only if one of these is wanted:
- **Smart fan:** control a smart plug from power or HR (browsers can't easily reach
  local-network devices).
- intervals.icu calls blocked by CORS (see Phase 0).
- BikeControl's network (OpenBikeControl) connection instead of keyboard mode.

## Settings
One `settings.json` in the data folder: FTP, zone boundaries, spiral threshold, gear
table, HR-mode limits, AI on/off, intervals.icu athlete ID. Secrets (API keys) are
stored separately and never written to the data folder.

## Data across two computers
Put the data folder in a synced cloud folder (OneDrive, iCloud Drive or Dropbox) so
the Windows PC and Mac share the same library, history and settings. Ride on only one
computer at a time.

## Out of scope
Multiple riders, treadmills, rowers, video, picture-in-picture, virtual worlds, ANT+,
deep analytics (intervals.icu covers that), .zwo.
