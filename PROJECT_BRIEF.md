# Project Brief — Personal Indoor Trainer App

A personal replacement for PerfPRO Studio, built on a fork of RustRide
(https://github.com/ProvidenceIT/rust-ride, MIT), a native Rust desktop app (egui UI,
btleplug Bluetooth). Single user, single trainer, not for distribution. Upstream has
been quiet since early 2026, so we treat the fork as ours and don't plan to merge from
it.

## Hardware and environment

| Item | Detail | Implication |
|---|---|---|
| Trainer | Wahoo KICKR 2018 (v4) | Bluetooth FTMS on firmware v3.5.1+. Update firmware in the Wahoo app before Phase 1. |
| Drivetrain | Zwift Cog (single cog), old bike that stays on the trainer | ERG is unaffected. Outside ERG the rider is in one fixed gear, so **the app provides virtual shifting itself** (the KICKR v4 can't do Zwift virtual shifting). |
| Heart rate | Chest strap | Read directly over Bluetooth (Heart Rate Service), not through the KICKR. |
| Computers | Mac; Windows PC later | Native app built from source with `cargo`. Hardware testing and riding are on the Mac for now; the user deferred the Windows PC on 2026-12-13. CI still builds and tests on Windows so it keeps working. Linux is used only by CI. |
| Video | Watched on a separate TV | Ride screen shows numbers only, readable from across the room. No video, no overlay. |
| Controller | BikeControl on iPhone (paid, v7.4.0) acting as a Bluetooth keyboard. No Zwift Click/Play yet. | Everything mid-ride works from keyboard shortcuts. A future Click/Play plugs into BikeControl with no app changes. |
| Fan | Wahoo KICKR Headwind | Runs on its own (heart-rate or speed mode); the app doesn't control it. If it's paired to the HR strap or the KICKR it may use one of that device's Bluetooth connections, so check this first if the app can't find a sensor. |
| Training log | intervals.icu | Push rides there; pull planned workouts from there. No deep analytics in the app. |
| Workout sources | TrainerRoad library (.mrc); FasCat plans via Garmin Connect; intervals.icu calendar | See "Workout sources" below. |

## Starting point: what RustRide gives us

Audited 2026-12-13 at upstream commit `dd6240a`. RustRide's README (and our handoff)
describe more than works: many modules look finished, but the app wires up few of them,
and the code at HEAD does not compile.

| Area | State in RustRide | Plan |
|---|---|---|
| Build | **Does not compile.** On rustc 1.97 (Linux) the library has 83 errors and its unit tests 434. Causes date from the January 2026 bulk merges: a raw-string syntax error in `src/social/export.rs`, calls to newer `keyring`/`rumqttc` APIs than `Cargo.toml` pins, non-`Send` audio futures, and duplicate struct fields in the settings UI. `Cargo.lock` is stale (a build re-resolves it). | Phase 0. Most errors are in modules we delete. |
| Size | About 225,000 lines of Rust in about 30 modules. Most of it is out of scope: 3D worlds, racing, social/LAN multiplayer, career and achievements, ML coaching, a React Native companion app, video, voice control, Stream Deck, a headless daemon, i18n, ANT+. | Delete in Phase 0. |
| Sensors | FTMS Indoor Bike Data, Cycling Power and Heart Rate parsing; discovery, reconnection and a sensor cache. `SensorManager` pulls in about a dozen other sensor modules (ANT+, conflict handling, quality scoring and more). | Trim to FTMS and heart rate in Phase 0, enough to show live data. Phase 1 replaces it with Fiets' FTMS crate. |
| ERG control | Building blocks only. `SensorManager::set_target_power` and `set_simulation_grade` exist but nothing calls them. No FTMS Request Control is sent, the Control Point isn't subscribed for indications (the trainer refuses control writes without both), responses aren't checked, and the FTMS Feature characteristic is never read. Set Target Resistance is sent as two bytes; FTMS 1.0 defines it as one (uint8, 0.1 steps). | Phase 1, starting from Fiets' FTMS crate. |
| Workout engine | `WorkoutEngine` is a tick-driven state machine (start, pause, skip, extend, power offset, pause on trainer disconnect) with unit tests. `src/app.rs` keeps it in an unused `_workout_engine` field. | Wire it in Phase 1. |
| Workout files | `parser_mrc.rs` exists but nothing calls it; the import dialog says "File picker not yet implemented". It stores % FTP as a whole number, so a line like `5.00 62.5` fails to parse and is silently dropped; `.erg` watts are read as percentages; cue text is kept only if it lands exactly on a segment start; times are truncated rather than rounded. `exporter_mrc.rs` writes `.mrc`. | Rewrite the reader in Phase 2; adapt the writer. |
| Workout model | A flat list of segments with whole-number % FTP and one optional cadence range and text per segment. No repeats, no open-ended steps, no multiple cues. | Extend in Phase 2. |
| Recording and FIT | `RideRecorder` (1 s samples, crash recovery to SQLite) and a hand-written FIT activity exporter with tests. The app keeps the recorder in an unused `_ride_recorder` field, so nothing is recorded. The recorder reads the wall clock (`Utc::now()`) when a ride finishes. The exporter declares uint8 fields with base type `0x00` (enum) instead of `0x02`, so strict FIT readers may misread them. | Wire and fix in Phase 1. |
| Screens | Workout Library, Ride Summary, Ride History and Ride Detail exist in `src/ui/screens/`, but `src/app.rs` shows "coming soon" for them (and about 15 others). The ride screen (big metrics, full-screen/TV mode, zone colours) and Sensor Setup are live. | Wire the ones we need. |
| Storage | SQLite with about 80 tables (FTP lives there too), plus `config.toml`, both in the OS app-data folder. | Keep SQLite only for the crash-recovery autosave. See "Data and settings". |
| Secrets | `keyring` 2.x is pinned, but the code calls the 3.x API. Only the code we delete uses it. | Remove in Phase 0; add it back in Phase 6 for the Claude, intervals.icu and Strava secrets. |
| Keyboard | A few hard-coded keys on the ride screen (Space, F, +/−, G, V) and an unused shortcut table in `src/input/keyboard.rs`. | Phase 4. |
| Integrations | Strava, TrainingPeaks and Garmin Connect upload clients (the Garmin one uses Connect's private web endpoints and reads its app credentials from environment variables), MQTT smart-fan control, weather, streaming. No intervals.icu. The Strava client keeps its tokens in the OS keychain, but no screen uses it and nothing in the app sets its app credentials. | Delete all of `src/integrations/` in Phase 0. Phase 7 writes a small Strava upload from scratch. |
| Tests | About 5,300 test functions, none of which build today. No trainer abstraction: `SensorManager` calls btleplug directly, and `tests/integration/sensor_mock.rs` only builds byte packets. No fake trainer. | Phase 1 adds the `Trainer` trait and `FakeTrainer`. |
| CI | The Windows and macOS jobs wait for self-hosted runners this fork doesn't have, and workflows run only on `main`/`master`/`develop`. The fork has no Actions runs yet. | Phase 0. |
| License | `Cargo.toml` and README say MIT, author "Providence IT"; there is no LICENSE file. Fine for personal use. | Keep the attribution. |
| Repo | `areiter80/indoor_ride` is **public** (a GitHub fork of a public repo can't be made private). | No personal files in git; see "Data and settings". |

## Formats

- **Master saved format:** workout shorthand text (`.txt`, grammar below). The builder,
  the AI and `tools/garmin_pull.py` all produce it. It holds what `.mrc` can't: cadence
  targets, coaching cues and repeat structure.
- **Import:** `.mrc` (TrainerRoad), `.erg`, `.fit` workout files, shorthand `.txt`.
  `.erg` stores absolute watts: convert to % FTP using the FTP in the file header; if
  the header has none, ask which FTP to use.
- **Export:** `.mrc`, for use in other apps. It drops cadence targets and flattens
  repeats; say so when exporting.
- **Ride history:** `.fit` activity files.
- **Remove:** `.zwo` import and export (`parser_zwo.rs`, `exporter_zwo.rs`, their tests
  and fixtures) and RustRide's built-in seeded workout library (`workouts/library.rs`).
- Import never guesses silently: a line it can't read is an error with a line number.

### Workout shorthand (v1)

Modeled on intervals.icu's workout text and matching what `tools/garmin_pull.py` writes:

```
# SST 3x15
# From Garmin Connect, scheduled 2026-12-14.
Warmup
- 10m ramp 50-75%

Main Set 3x
# cue: Stay seated, smooth pedaling
- 15m 88-93% 90rpm
- 5m 55%

Cooldown
- 8m ramp 65-45%
```

| Element | Syntax | Meaning |
|---|---|---|
| Comment | `# text` | Ignored. The file name is the workout name; leading comments are its description. |
| Cue | `# cue: text` | Shown (and later beeped) at the start of the next step. Cue text never goes on the step line. |
| Block | `Warmup`, `Main Set`, `Cooldown`, any header line | Starts a block; a blank line ends it. A block with no steps is an error. |
| Repeat | `Main Set 3x`, or `3x` alone as the header | Repeats the block. One level only; nested repeats are expanded on import. |
| Step | `- <duration> <target> [cadence]` | One step. |
| Duration | `1h5m`, `12m`, `1m30`, `30s`, `lap` | `1m30` is 1 minute 30 seconds. `lap` is open-ended: the step lasts until the rider skips. |
| Target | `92%`, `62.5%` | Steady, % FTP; decimals allowed. |
| | `88-93%` | Range: ERG holds the midpoint, the screen shows the band. |
| | `ramp 50-75%` | Linear change across the step. |
| | `250w`, `240-260w` | Absolute watts; doesn't scale with FTP. |
| | `freeride` | No ERG target; resistance or simulation mode. |
| Cadence | `90rpm`, `85-95rpm` | Shown as a target, not enforced. |

Comments and `# cue:` lines are our additions; intervals.icu's own workout text has
neither.

Not in v1: zone targets (`Z3`), heart-rate targets (`Z2 HR`, `130-140bpm HR`) and
distance steps (`2.00km`). `garmin_pull.py` still writes those today; until its review
fixes land (see `HANDOFF.md`), such lines fail to parse with a clear error.

## Data and settings

- **Data folder:** chosen by the user on first start. It can live in a synced cloud
  folder (OneDrive, iCloud Drive or Dropbox) so the Windows PC and the Mac share it. Ride
  on one computer at a time.
  ```
  <data folder>/
    settings.toml          FTP, zones, power limits, spiral threshold, gear table,
                           HR-mode limits, AI on/off, intervals.icu athlete ID, key map
    workouts/              shorthand .txt (the library); subfolders allowed
    workouts/originals/    imported .mrc/.erg/.fit files, kept as received
    workouts/garmin/       garmin_pull.py --out target (its raw/ folder is ignored)
    rides/                 .fit activity files
    ftp-history.csv        each FTP change: date, watts, where it came from
  ```
- **Plain files are the source of truth, and there is no library database.** The app
  reads the workout and ride files at startup and keeps what it needs in memory. Add a
  cache only if startup gets noticeably slow.
- **Safe writes.** Every write to the data folder goes to a temporary file in the same
  folder and is then renamed over the target, so a crash or the sync client never sees
  half a file.
- **Local only** (OS app-data folder, never synced): the path to the data folder, the
  SQLite autosave of the ride in progress (crash recovery; cleared only after the
  ride's `.fit` has been safely written), logs, window state, the upload queue for
  intervals.icu and Strava. SQLite never goes in the synced folder: the sync client and
  the app writing at once can corrupt it.
- **Secrets** (Claude and intervals.icu API keys, Strava client secret and tokens): the
  OS keychain (Windows Credential Manager, macOS Keychain) through `keyring`, with its
  native Windows and macOS stores enabled. Never in the data folder, `settings.toml` or
  environment variables.
- **Personal files never go into git.** The repo is public. TrainerRoad test fixtures go
  in `tests/fixtures/private/` (gitignored); tests that need them skip when it's
  missing. `garmin_workouts/` is gitignored too.

## Workout sources

- **TrainerRoad:** bulk-import the `.mrc` library once (Phase 2).
  Lines starting with `;` (PerfPRO Studio writes one into the header) are comments and
  are skipped (2026-12-21). TrainerRoad's own exports write the column line as
  `MINUTES FTP` (sometimes `MINUTES` and `FTP` on two lines), with powers in percent of
  FTP; both are read as `MINUTES PERCENT`. A step at exactly the steady max isn't above
  it (the steady max is whole watts, rounded down).
- **FasCat:** FasCat (CoachCat) sends workouts to Garmin Connect and has no file export
  or API. `tools/garmin_pull.py` (python-garminconnect, MIT, unofficial) pulls the
  scheduled ones and writes shorthand into `workouts/garmin/`. It hasn't run against a
  real account yet, and five review fixes are open (see `HANDOFF.md`). Fallbacks if
  Garmin breaks it: paste FasCat's text into the builder (AI, Phase 6), or paste it into
  intervals.icu and use the sync (Phase 7).
- **intervals.icu:** today's planned workout (Phase 7).

## Power limits

- A hard **absolute ceiling** in watts (`settings.toml`) applies to every target, whatever
  its source. It catches typos like `1500%`.
- A **steady max**, default 150% FTP, applies only to targets the app makes up:
  intensity offsets, HR mode and the reconnect ramp.
- Workout steps above the steady max are allowed but flagged in the preview. A step
  above it that lasts longer than about a minute (configurable) is an import error.

## Features (in build order)

### Phase 0 — Clean fork, green build
No rider-visible features. Goal: a small codebase that builds and passes its tests in CI
on Windows, macOS and Linux.
- **First**, add `tests/fixtures/private/` and `garmin_workouts/` to `.gitignore`.
- **What stays** (each trimmed to what the rest still uses):
  - `main.rs`, `lib.rs`, and `app.rs` gutted down to the screens below.
  - `sensors/`: FTMS and heart-rate discovery, connection, parsing and reconnection
    (`manager.rs`, `ftms.rs`, `types.rs` and what they need).
  - `workouts/`: `types.rs`, `engine.rs`, `parser_mrc.rs`, `exporter_mrc.rs`.
  - `recording/`: `recorder.rs`, `types.rs`, `exporter_fit.rs`.
  - `metrics/`: `calculator.rs`, `smoothing.rs`, `zones.rs` (NP, TSS and IF live here).
  - `storage/`: `config.rs`, `database.rs`, `schema.rs`, cut down to the ride autosave
    and what the kept code still reads.
  - `input/keyboard.rs`.
  - `ui/`: theme, widgets, dialogs, and the screens Ride, Sensor Setup, Workout Library,
    Ride Summary, Ride History, Ride Detail and Settings.
- **Delete everything else** in `src/`, with its screens, tests, fixtures, docs, assets
  and Cargo dependencies. That includes `world/`, `racing/`, `social/`, `networking/`,
  `leaderboards/`, `career/`, `achievements/`, `goals/`, `power_profile/`,
  `training_plans/`, `ml/`, `gradient/`, `video/`, `voice/`, `audio/` (including
  text-to-speech), `companion/` and `companion-app/`, `daemon/`, `cli/`, `ipc/` (with
  the `rustride-cli` binary and `assets/rustride.service`), `hid/`, `accessibility/`,
  `i18n/`, `onboarding/`, all of `integrations/` (Strava, TrainingPeaks, Garmin, MQTT
  fan control, weather, streaming), all of `metrics/analytics/`, every
  `storage/*_store.rs`, `recording/exporter_tcx.rs` and `exporter_csv.rs`,
  `input/gestures.rs` and `touch.rs`, ANT+ (`sensors/ant/`, `dual_protocol`) and the
  other sensor extras, `.zwo` support, the seeded workouts, the route fixtures,
  `scripts/` and `.github/workflows/release.yml`.
- Delete upstream's planning tooling: `specs/`, `docs/specs/`, `.specify/`,
  `.auto-claude/`, `.auto-claude-status`, `.claude/commands/speckit.*`,
  `.claude_settings.json`.
- Fix the remaining compile errors on the current dependency versions first. Commit a
  fresh `Cargo.lock`; CI builds with `--locked`. Then, each in its own commit: bump
  `fitparser` (0.5 → 0.12) and drop the direct `wgpu` dependency (only `world/` used
  it). `btleplug` stays at 0.11, the version Fiets' FTMS crate uses. The egui/eframe
  upgrade comes later, on its own.
- CI on GitHub-hosted `ubuntu-latest`, `windows-latest` and `macos-latest`, on pushes to
  any branch and on pull requests: `cargo fmt --check`, `cargo clippy --all-targets -- -D
  warnings`, `cargo test`, `cargo deny check licenses` (fails on GPL or AGPL
  dependencies) and `cargo machete` (unused dependencies). Drop the ARM64 cross-compile,
  docs and release jobs.
- Rewrite the README for this fork: what it is, how to build on Windows and Mac, credit
  to RustRide.
- **Done when:**
  - fmt, clippy, tests, `cargo deny` and `cargo machete` pass locally and in CI on all
    three systems;
  - `Cargo.toml` no longer lists `rumqttc`, `tts`, `rodio`, `cpal`, `hidapi`, `mdns-sd`,
    `glam`, `gltf`, `noise`, `fluent`, `vosk`, `gpx`, `clap` or `wgpu`;
  - the app starts on the Mac and shows live power and cadence from the KICKR and heart
    rate from the strap (Windows deferred; see Hardware).
- **Status (2026-12-13):** done on the Mac. The rider checked the scan, connecting the
  KICKR and the strap, live data on Free Ride, FTP kept across a restart, reconnecting
  after the KICKR is power-cycled, and the Wahoo app connecting after this app quits. All
  checks pass locally. GitHub Actions was turned on later; its first run (2026-12-14, on
  the Phase 1 code) passed on Linux, Windows and macOS.

### Phase 1 — Core ride loop on the KICKR
- **Data folder.** Choose it on first start; create `settings.toml` and `rides/`. FTP
  moves from SQLite to `settings.toml`. File reads and writes (including the existing
  `*_to_file` and `*_file` helpers) move into `src/storage/`, using safe writes.
- **Hardware check.** Update KICKR firmware. On connect, read and log the FTMS Feature
  (0x2ACC), Supported Power Range (0x2AD8) and Supported Resistance Level Range (0x2AD6,
  sint16 values in 0.1 steps) characteristics. Record which control operations the
  KICKR supports (target power, target resistance, simulation parameters, wheel
  circumference, spin-down) and its ranges in `docs/kickr-ftms.md`. Later phases depend
  on this list.
- **Copy Fiets' FTMS crate.** Copy `crates/fiets-ftms` from Fiets (commit `1cf6eaa`)
  into `crates/ftms/` as a workspace member, with Fiets' MIT license file and a note of
  the source commit. It replaces RustRide's FTMS and heart-rate code: discovery,
  Indoor Bike Data and Heart Rate parsing, the Control Point client (indications,
  Request Control, response codes) and the link supervisor (reconnects with back-off).
  Remove what we don't use, and add our safety rules where they belong.
- **Test seams.** A `Trainer` trait over that crate, and a `FakeTrainer` (start from
  Fiets' test fakes in `testing.rs`) that records control writes, simulates power and
  cadence, and can fail or disconnect on cue. Time comes in as an argument; tests pass
  it by hand. Data-folder tests run in `tempfile` directories.
- **FTMS control done properly.** Subscribe to Control Point indications, send Request
  Control and Start/Resume, and check the result code of every response. Every Control
  Point write goes through one command filter, adapted from OsmolControl's
  `crates/bike-protocol/src/ftms_control.rs` (commit `aab7809`, MIT): only the opcodes
  we use, targets clamped to the power limits and to the ranges the trainer reported, a
  rate limit, and one write in flight at a time (wait for its indication or a timeout
  before the next).
- **Ride controller** (not UI code): owns the `WorkoutEngine`, the `Trainer` and the
  `RideRecorder`. It ticks once a second, sends ERG targets when they change, records
  samples, and handles pause, resume, skip and end. The recorder takes the end time as
  an argument instead of reading the clock. Fully tested with `FakeTrainer`.
- **Safety** (see "Power limits"):
  - Pause: send a low target.
  - End, app exit or an error: send a low target, then Reset, which releases control.
  - Link lost: nothing can be sent. Stop the workout clock and show it on screen.
  - Reconnect: subscribe to indications, Request Control, Start, a low target, then ramp
    up to the workout's target over a few seconds.
  - A failed control write is shown on screen.
- **FIT.** Fix the uint8 base type. Tests decode every file the exporter writes with
  `fitparser` and check the records come back.
- Load a hand-written `.mrc` with whole-number percentages (the current parser drops
  decimals), ride it in ERG, record it, and save a `.fit` to `rides/`. Upload it to
  intervals.icu by hand and check that it looks right.
- **Ride:** 10 minutes of fixed-watt ERG on the Mac, then one short structured
  workout. Then, at 300 W in ERG, kill the app (Task Manager or Force Quit) and note what
  the KICKR does on its own; write it in `docs/kickr-ftms.md`.
- **Status (2026-12-15):** the Mac ride passed. All checks pass locally,
  including an end-to-end test that rides a `.mrc` from the data folder in ERG on Fiets'
  fake trainer and decodes the saved `.fit`. The `.mrc` reader is still the old one
  (whole percentages); Phase 2 replaces it. On the Mac (2026-12-14): the data folder
  screen works, and the KICKR's firmware (3.5.2) and FTMS report are in
  `docs/kickr-ftms.md`. On 2026-12-13 the rider rode 10 minutes of ERG at 150 W:
  power held at 147–152 W, the `.fit` saved, and intervals.icu shows it correctly.
  On 2026-12-14 pause and end passed too. A paused ride's `.fit` now marks each pause
  as a timer stop and keeps later records at their real times, its laps follow the steps
  as ridden (Skip step included), and it names "Indoor Ride" as the recording device.
  On 2026-12-15 the structured workout, Cmd+Q and force quit passed. The power-cut
  check failed: on macOS, btleplug forgets a device once the OS reports it
  disconnected, and the app kept retrying on that dead connection. The app now
  follows each connected device by its id, scans while one is missing, and connects
  to it again when it's found (`src/sensors/follow.rs`). Each start keeps the run
  before's log as `previous-run.log`. Ridden again the same day, the reconnect passed;
  the lost-connection message now goes once the trainer is back. Still to note in
  `docs/kickr-ftms.md`: what the KICKR did on its own after the force quit.

### Phase 2 — Formats and library
- Extend the workout model: decimal % FTP, repeat blocks, open-ended (`lap`) steps,
  ranges as well as ramps, cues per step, cadence ranges.
- In `src/workouts/`, each converting to and from the model: shorthand reader and writer
  (round-trip tests), `.mrc` and `.erg` reader (adapted from Fiets' `erg.rs`, which
  already reports errors by line, reads the header FTP and rounds times), `.mrc` writer
  (adapted from `exporter_mrc.rs`), `.fit` workout reader (`fitparser`; Fiets'
  `fit_workout.rs` shows which fields matter, such as power targets above 1000 meaning
  watts + 1000).
- The library is the data folder's `workouts/`. Import keeps the original in
  `workouts/originals/` and writes shorthand next to it.
- Unit tests against 10–20 real TrainerRoad `.mrc` files in `tests/fixtures/private/`
  (never committed), plus small synthetic fixtures that are committed.
- Bulk-import the full TrainerRoad library. Report any files that fail to parse.
- Wire the Workout Library screen: list, import, start a ride.
- **Status (2026-12-15):** done. On the Mac, steps 1–6 of `docs/phase2-library.md`
  passed (import in place, files, drag and drop, the TrainerRoad folder, export); the
  rider skipped the `Library check` ride; it was ridden and passed in Phase 4's check
  on 2026-12-15.
  The model has decimal % FTP and watts, steady, band, ramp and free-ride targets,
  `lap` steps, cadence ranges, cues per step and one level of repeat blocks; the engine
  rides it (a band at its midpoint, a lap step until Skip step). Readers: shorthand
  (with a writer and round-trip tests), `.mrc`/`.erg` (adapted from Fiets' `erg.rs`;
  `[COURSE TEXT]` is left out with a note, since files disagree on its time units) and
  `.fit` workouts (`fitparser`; watts stay watts; zones, heart-rate and distance steps
  are errors). `.mrc` export from the Workouts screen, listing what `.mrc` left out. The library is
  `workouts/**/*.txt`. Import keeps originals in `workouts/originals/`, moves files
  dropped into `workouts/` there once imported, never overwrites (an identical file
  counts as unchanged, a different one gets a number), asks for an FTP for watts files
  without one, reads non-UTF-8 text as Windows-1252 with a note, checks that the
  shorthand written reads back as the same workout, and reports every failure with its
  reason. Steps above the steady max are flagged in the preview; long ones are errors
  when importing and loading. Free-ride steps hold the low target until resistance mode
  comes (Phase 4). Not done: running the bulk import on the rider's TrainerRoad
  library, and the 10–20 private `.mrc` fixtures (`tests/fixtures/private/`; the test
  that imports them skips while the folder is missing).

### Phase 3 — Library search
- For each workout, calculate at the current FTP: duration, TSS, IF, NP (from the target
  profile using a 30-second rolling average), and time in each zone.
- Auto-tag by zone mix (Recovery, Endurance, Tempo, Sweet Spot, Threshold, VO2,
  Anaerobic).
- Search and filter by duration range, TSS range, IF and tag. Sort by any column.
- Calculated in memory at startup and again when FTP changes.
- **Status (2026-12-15):** done. All steps of `docs/phase3-search.md` passed on the
  Mac, and TSS and IF matched TrainerRoad's for the workouts compared. The zones are in `settings.toml` under `[zones]` (the tops
  of zones 1–6 and the sweet spot, in % FTP; Coggan's by default).
  `metrics::workout_stats` works out each workout's numbers when the library is read
  (opening Workouts, Refresh, after an import), so a new FTP from the Settings screen or
  `settings.toml` shows the next time the library opens. The profile is the target ERG
  holds each second (a band at its midpoint, a ramp sampled mid-second); NP is the
  fourth-root mean of its 30-second rolling average (the plain average under 30 s);
  IF = NP / FTP; TSS = hours × IF² × 100. Free-ride time counts in the duration but not
  in TSS, IF, NP or zones, and lap steps aren't counted (the time shows a `+`). Tags:
  each second's stress (its share of FTP, squared) goes to a band (recovery, endurance,
  tempo below the sweet spot, sweet spot, threshold above it to the top of zone 4, VO2,
  anaerobic above zone 5). If under 25% of the stress is tempo or harder, the tag is
  Endurance or Recovery, whichever has more; otherwise the harder band with the most
  stress. The Workouts screen is a table (name, time, TSS, IF, NP, tag), sorted by a
  click on a header, with a name filter, minute, TSS and IF ranges and a tag; the
  preview adds the numbers and the time in each zone. Filters compare the values as
  shown (TSS whole, IF to two places).
- **Folders (2026-12-21):** a **Folder** menu filters the library to one folder of
  `workouts/` (and its subfolders), to the workouts in no folder, or to all. It appears
  once any workout is in a folder. Sources are kept apart by folder (`TrainerRoad/`,
  `FasCat/`, `intervals.icu/`); **Import folder…** already keeps the chosen folder's
  name.

### Phase 4 — Ride screen and control
- Adapt RustRide's ride screen to a big-numbers layout: power, target, interval time
  remaining, heart rate, cadence, the current cue. Background colour follows the current
  target zone. Readable from across the room.
- Keep the computer and display awake during a ride (`keepawake`).
- **ERG spiral protection:** if cadence stays below a threshold (default 60 rpm for
  3 s), switch to resistance mode until cadence recovers, then return to ERG with a ramp.
- **Keyboard shortcuts** for everything a rider needs mid-ride: pause/resume, skip
  interval, intensity ±1%/±5%, shift up/down, mode switch. One key map in
  `settings.toml`; a printable key-map page to set up BikeControl.
- **Interval beeps:** a short countdown before each interval change, on/off in settings.
  Simple tones only; RustRide's audio engine was deleted in Phase 0.
- Wire Ride Summary and a simple Ride History list (from `rides/`).
- **Status (2026-12-15):** done. Every step of `docs/phase4-ride.md` passed on the Mac,
  including the `Library check` ride (Phase 2's step 7). What was built:
  - **Resistance mode** (Set Target Resistance Level, through the command filter like
    every other write) holds a level in % of the trainer's reported range (the KICKR's
    is 0.0–10.0). It's used for free-ride steps, for the rider's own switch out of ERG
    (M), and by spiral protection. Shift up/down changes the level by
    `[resistance] step_percent` (5%); in ERG shifting does nothing. Phase 8 replaces
    this with virtual gears. Back in ERG after any resistance, the target ramps up from
    the rider's current power over `[spiral] ramp_seconds` (10 s).
  - **Spiral protection** counts riding seconds: under `cadence_rpm` (60) for `seconds`
    (3) lets ERG go to `resistance_percent` (10%) with a message on screen; at or above
    `recover_rpm` (70) for `recover_seconds` (2) brings ERG back with the ramp. It only
    watches ERG workout targets, starts once a cadence reading has arrived, and counts a
    stale cadence as 0.
  - **Intensity** scales the workout's targets, 50–150%. Above 100% it's capped at the
    steady max (it never lowers a workout target).
  - **Fail-safe in any mode:** pause sends the low ERG target; end sends the low target
    and then Reset.
  - **Keys** live in `[keys]` (egui key names); `src/ui/keys.rs` maps presses to ride
    actions, ignoring repeats and keys held with ⌘, Ctrl or Alt. End takes two presses.
    **Print key map** writes `key-map.html` to the data folder and opens it. Upstream's
    unused `src/input/` was deleted.
  - **Ride screen:** big tiles (power, target, step time left, heart rate, cadence),
    the cue and the next step, a mode line, and the background in the target's zone
    colour (neutral when paused or in resistance mode).
  - **Beeps** (`[sound] interval_beeps`): three short tones before a step changes and a
    longer one on the change (not on a skip), played with `rodio` on its own thread.
    Linux (CI only) is silent.
  - **Keep awake:** a `keepawake` guard (display and idle sleep) from the start of a
    ride until its file is saved.
  - **Ride Summary and History:** `recording::fit_summary` reads a saved ride's session
    back from its `.fit` (IF and TSS from its NP, timer time and recorded FTP);
    `storage::ride_history` lists `rides/*.fit` newest first, with unreadable files
    listed and the reason. The ride screen shows the summary when a ride ends.
    Upstream's unused summary, history and detail screens were replaced.

### Phase 5 — Workout builder (no AI)
- Shorthand editor with a live chart preview, live TSS/IF/duration, and parse errors
  with line numbers. Saves shorthand; `.mrc` export on request.
- **Rescaling:** "fit to N minutes" (scale recoveries and endurance blocks first, keep
  key intervals) and "intensity ±N%". Pure math, no AI.
- **Status (2026-12-15):** done. Every step of `docs/phase5-builder.md` passed on the
  Mac (no trainer needed); CI is green on Linux, Windows and macOS. What was built:
  - **Builder screen** (`src/ui/screens/builder.rs`), opened from Workouts by **New
    workout** or **Edit** (broken files too). The text is read on every change by
    `workouts::draft::analyse`: the workout, its high steps with their lines, its stats,
    and the problem with its line number, which the editor marks in red. High steps are
    amber, cues and headers set apart, and the step under the chart's pointer shaded.
  - **Chart** (`src/ui/chart.rs`): steps in zone colours, bands shaded across their
    range, ramps, free rides hatched, laps with a dashed edge; hover names the step. Used
    in the builder and the Workouts preview.
  - **Saving** (`storage::workout_edit`): the text exactly as typed, comments included,
    only when it reads, written atomically. The file name comes from the name, in the
    edited file's folder; a new name makes a new file and never overwrites another
    workout. If the file's bytes changed since it was opened, Save asks ("Save anyway").
  - **Fit to N minutes** (`workouts::rescale`): flexible steps (peak at or below the top
    of zone 2, and free rides) scale first, within ×0.5–×2; key steps scale only if that
    isn't enough, within the same bounds, otherwise it says which lengths the workout
    fits into. Lengths round to 5 s, with the rounding left over put on the longest
    changed step outside a repeat. Open-ended steps aren't counted.
  - **Intensity ±N%** (up to ±50% at a time) multiplies every target, % rounded to 0.1
    and watts to whole watts; free rides stay. Both tools rewrite only the step lines
    that change (`shorthand::rewrite_steps`), keeping comments, headers and line endings,
    and one **Undo** puts the text back.
  - Leaving or closing the window with unsaved changes asks first.

### Phase 6 — AI features (behind an on/off switch)
- Global setting **AI features: On/Off**. When Off, every AI control is hidden and the
  AI module isn't created, so no request to Anthropic can happen. Everything else works
  normally.
- The user's own Claude API key, in the OS keychain only; never committed or logged.
- **AI builder:** a plain-English request, or pasted FasCat workout text → Claude returns
  shorthand → the normal parser and preview → the user edits or saves. The AI never
  writes files directly.
- **Ride debrief summary:** two or three sentences on planned vs. actual.
- Model: start with `claude-haiku-5-5`; move to `claude-sonnet-5-5` only if quality is
  lacking. There is no official Anthropic SDK for Rust: call the Messages API over HTTPS
  with `reqwest`, following the current API docs. Check the stop reason before using the
  text.
- **Status (2026-12-15):** done. Every step of `docs/phase6-ai.md` passed on the Mac,
  with a real Claude API key; CI is green on Linux, Windows and macOS. What was built:
  - **Switch:** `[ai] enabled` (default false) and `model` in `settings.toml`, the
    switch on the Settings screen. The app holds `Option<ai::Ai>`, created only while
    the switch is on; with it off the builder and ride screens draw no AI controls.
  - **Key** (`src/secrets.rs`): the keyring project's core crate with its native stores
    (macOS Keychain, Windows Credential Manager), behind a `SecretStore` trait with an
    in-memory fake for tests. No fallback store: Linux (CI) has none. `Secret` has a
    redacted `Debug` and no `Display`; keychain errors are turned into text without the
    value. Keychain calls run off the UI thread.
  - **Client** (`src/ai/`): reqwest with rustls (aws-lc) and the OS's certificate
    checks, API version `2026-10-21`, no sampling settings, effort and structured output
    in `output_config`, thinking left adaptive. Blocks are read by type, the stop reason
    is checked first (`max_tokens` and `model_context_window_exceeded` are "cut off",
    `refusal` names its category), and errors are told apart by status and type:
    401, 402, 403, 404, the spend limit on 429, and 400 are final; 429, 5xx, 529 and
    lost connections are tried up to three times, waiting 2 s, 4 s or the API's
    `retry-after` (up to 20 s). The key goes in the `x-api-key` header, marked
    sensitive, and is never logged.
  - **AI builder** (`ai::writer`): the shorthand grammar, an example, the power limits,
    the rider's FTP and zones, and the editor's workout if there is one. The answer is
    JSON (`name`, `shorthand`, `note`) under a schema; the shorthand is read with
    `draft::analyse`, and a problem gets one repair turn that passes Claude's answer back
    unchanged, thinking blocks included. The result replaces the editor's text with
    Undo; a workout still wrong after the repair goes in with its problem marked.
  - **Debrief** (`ai::debrief`): when a workout ride is saved, its samples are split at
    each step's lap and written out, planned against ridden (time, average target,
    power, heart rate, cadence; skipped, ended early, not reached), with the totals and
    TSS/IF from the saved file. Plain text at low effort; shown under the totals with
    **Ask again** if it fails. Fixed-power, free and History rides get none.

### Phase 7 — intervals.icu and Strava sync
- intervals.icu: API key (OS keychain). No athlete ID setting: the API's athlete `0`
  means the key's owner.
- Pull today's planned workout from intervals.icu into the ride screen, in a format we
  import (never `.zwo`).
- Upload each finished `.fit` automatically to **intervals.icu and Strava** as soon as
  it's saved, with a retry queue (app-data folder) if offline and a separate status for
  each. The rider's fueling app (fuelplan) reads rides from intervals.icu and needs each
  one there within 5 minutes: see `docs/fuelplan-requirements.md`.
- intervals.icu upload: the `.fit` straight to intervals.icu, named after the ride's
  title, with a stable `external_id` built from the start time. Before retrying after an
  error, list that day's activities and don't upload again if the `external_id` is
  there.
- Strava matters for FasCat, which reads completed rides from Strava (the rider has used
  this). Rides don't go to Garmin Connect, which would add a second copy on intervals.icu
  through its Garmin import (decided 2026-12-14).
- Strava, written fresh (RustRide's client was deleted in Phase 0): the user creates
  their own Strava API application and connects once in the browser. The client secret
  and tokens live only in the keychain. Upload the `.fit`, then check until Strava has
  processed it. A settings screen connects and disconnects.
- Rides must reach intervals.icu directly, never through Strava, whose activities
  intervals.icu's API returns as empty stubs. Since 2026-12-14 intervals.icu imports
  from Garmin Connect only (the rider turned its Strava import off), and the app never
  uploads to Garmin Connect, so each ride arrives once. A Garmin device recording the
  same ride would add a second copy.
- **Done when** fuelplan's acceptance check passes (end of
  `docs/fuelplan-requirements.md`): exactly one activity per ride, uploaded, typed as a
  ride, with power, the right start time, moving time and device name.
- Use the current API docs at intervals.icu and Strava rather than assuming endpoints.
  (Done: the cloud environment was given access to intervals.icu and Strava, and the
  code follows their current docs.)
- **Status (2026-12-16):** done. Every step of `docs/phase7-sync.md` passed on the Mac
  with the real intervals.icu and Strava accounts, fuelplan's acceptance check included;
  CI is green on Linux, Windows and macOS. What was built:
  - **Settings** (`[intervals] enabled`, `[strava] enabled` and `client_id` in
    `settings.toml`, all off by default) and an **Uploads** screen from Home: the
    switches, the intervals.icu key (checked with intervals.icu when saved; a refused key
    isn't kept), the Strava client secret, Connect and Disconnect. Keys, the client
    secret and Strava's tokens are only in the keychain (`src/secrets.rs`).
  - **HTTP** (`src/sync/http.rs`): one `Transport` trait over reqwest, with a scripted
    fake for tests; request bodies and auth have redacted `Debug`.
  - **intervals.icu** (`src/sync/intervals.rs`): upload (`POST
    /athlete/0/activities`, multipart `file`, with `name`, `external_id` and
    `paired_event_id`); the activities from a day either side of the ride, to find its
    `external_id`; today's planned rides (`/events?category=WORKOUT`) and a planned
    workout's `.mrc` (`/events/{id}/download.mrc`).
  - **Strava** (`src/sync/strava.rs`, `src/sync/oauth.rs`): the browser connect with a
    one-time listener on `127.0.0.1` and a `state` check, token refresh (refresh tokens
    rotate and are saved each time), upload (`data_type` fit, `trainer`, `external_id`),
    then a check every 2 s, then less often, until processed; "duplicate of activity"
    counts as already there. Disconnect revokes the token.
  - **Queue** (`src/sync/queue.rs`, pure logic; `src/storage/uploads.rs`, the file):
    `uploads.json` in the app-data folder, written atomically, with each ride's state
    for each service. Retries wait 30 s, 1, 2, 5, 10, then 15 minutes, or what the
    service asks for; a missing key or connection waits until the setup changes. Before
    each intervals.icu upload the activities around that day are checked for the ride's
    `external_id` (`indoor-ride-` and the start time in UTC, from the saved file), so a
    retry, a restart or **Upload** from History never makes a second copy.
  - **Worker** (`src/sync/service.rs`): one task on the app's runtime, woken when a ride
    is saved or a setting changes, otherwise every minute at most. On exit the app waits
    up to 10 s for an upload in progress.
  - **Screens:** each service's status under the ride's totals on the end screen and the
    summary (with **Upload** or **Try again** when needed), an Uploads column in
    History, "Uploading a ride…" in the status bar, and "Today on intervals.icu" above
    the Workouts list with **Get it**, which imports the plan into
    `workouts/intervals.icu/` and links a ride of it to the plan.
  - **Ride today's workout (2026-12-21):** Home shows today's planned rides while
    intervals.icu is on, each with a button that downloads it (as **Get it** does) and
    opens it in Workouts with the preview showing, so flagged steps are seen before an
    ERG ride; nothing starts until the rider presses **Ride**. The workout-to-event links
    are kept in `plan-links.json` in the app-data folder (this computer's, like
    `uploads.json`; links older than 14 days are dropped), so a ride of a downloaded
    workout is linked to the plan after a restart too.
    Checked on the Mac 2026-12-21: the button got the workout and opened it in
    Workouts, and a ride started after the app was quit and reopened was linked to the
    plan on intervals.icu.

### Phase 8 — Virtual shifting and other modes
- Virtual gear table (configurable number of gears and ratios, relative to the physical
  Zwift Cog). Shift up/down from the keyboard (and therefore BikeControl).
- Resistance mode and simulation (grade) mode use the virtual gear. The leading option:
  compute the power the rider would need for the current gear, cadence and grade with a
  simple bike physics model, and send it as an ERG target with a limit on how fast it
  can change. Copy this from OsmolControl's `crates/bike-gearing` (`lib.rs` and
  `shifting.rs`, not its cassette tables), with its MIT notice. The alternative is FTMS
  simulation mode with a scaled grade. Choose using what Phase 1 found the KICKR
  supports.
- **Heart-rate-controlled rides:** hold a target HR by adjusting ERG watts slowly (small
  steps, at most one adjustment every 15–20 s, within the steady max).
- **Decision (2026-12-16): power targets, not FTMS simulation mode.** The KICKR accepts
  both (`docs/kickr-ftms.md`). Power targets keep every load the gears ask for inside the
  command filter's power limits (they are the app's own targets, so capped at the steady
  max), work whatever physical gear the Zwift Cog is in, and use one physics model the
  app controls and can test, rather than the KICKR's grade model. Simulation mode stays
  unused.
- **Status (2026-12-16):** done. Every step of `docs/phase8-gears.md` passed on the Mac
  on the KICKR; CI is green on Linux, Windows and macOS. What was built:
  - **Gearing** (`src/gearing/`): copied from OsmolControl's `crates/bike-gearing`
    (`lib.rs`, `shifting.rs`) at commit aab7809, with its MIT license
    (`src/gearing/OSMOLCONTROL-LICENSE`). A drivetrain of chainrings, cassette and wheel
    gives the gears in order; `VirtualShifter` holds the gear and the road (grade, rolling
    resistance, air drag), works out the power for a cadence, and limits how fast it
    changes. Not copied: the cassette tables, templates, serde and FTMS parsing.
  - **Settings:** `[gears]` (chainrings, cassette, wheel, start gear, bike weight, rolling
    resistance, air drag, grade step and limit, how fast the power may change; by default
    one 50 ring and 22 cogs from 11 to 52, start in gear 10, 50x25) and
    `[heart_rate_mode]` (target, start, least and most watts in % of FTP, how often and
    how far the watts move, the dead band, how long without a heart rate). The old
    `[resistance]` section still loads and is dropped the next time the file is written.
    New keys `grade_up` (=) and `grade_down` (-).
  - **Controller:** the gears replace Phase 4's resistance mode (M, and every free-ride
    step). Each riding second in gears the power is the gear's at the current cadence,
    sent as the app's own ERG target (so the filter caps it at the steady max), moving at
    most `max_change_watts_per_second`; a shift applies at once. Entering gears starts
    from the power the rider makes (after a reconnect, from the low target); back in ERG
    the return ramp runs as before. Spiral protection still uses its resistance level.
    In gears the recorded speed and distance are the virtual bike's, and no target power
    is recorded. Pause, end, a lost link and a reconnect fail safe as in ERG.
  - **Heart-rate rides** (`src/ride/heart_rate.rs`): ERG starts at the start watts;
    every `adjust_seconds` (20) of readings, the average heart rate against the target
    moves the watts up by at most `step_watts` (5) or down by at most twice that, within
    the least and most watts (and the steady max); within the dead band they stay. After
    `no_heart_rate_seconds` (10) without a reading the watts drop to the start and the
    rider sees why. The intensity keys move the target heart rate; M switches to gears
    and back.
  - **Screens:** Start a ride offers **Ride in gears** and **Ride to heart rate** (the
    target defaults from settings); the ride screen shows the gear, grade and virtual
    speed, or the heart-rate target and the watts held, and lists the keys that apply.
    The builder's help says a free-ride step is ridden in gears.

### Phase 9 — Planning and fitness
- **Post-ride debrief (non-AI part):** compliance per interval, HR drift across repeated
  efforts, planned vs. actual chart.
- **FTP tracking:** an FTP history file in the data folder; suggest an FTP increase when
  ride data supports it; the user approves.
- **Weekly planner:** given a TSS target and available days and durations, propose a
  week from the library. The user approves before anything is scheduled.
- **Decisions (2026-12-16):** an approved week goes to the intervals.icu calendar, as
  `WORKOUT` events of type `VirtualRide` with the workout's `.mrc` (fuelplan matches
  planned and completed rides by sport and day, and rides upload as `VirtualRide`). FTP
  suggestions come from intervals.icu's eFTP, when it's at least 2% above the app's FTP;
  the app never writes the FTP to intervals.icu.
- **Status (2026-12-16):** done. Every step of `docs/phase9-planning.md` passed on the Mac;
  CI is green on Linux, Windows and macOS. What was built:
  - **Debrief** (`src/metrics/debrief.rs`, the ride end screen): each step's ridden
    time, target, power, percent of target (power against the recorded target, or the
    planned watts), heart rate and cadence; a step cut short is "skipped", one the ride
    ended in is "ride ended". Heart-rate drift: for each block repeated at least twice,
    its hardest step's heart rate over the second half of each round, as beats per watt,
    last round against the first. The chart is the plan, each step as long as it was
    ridden, with 10-second power over it. The AI debrief uses the same step split.
  - **FTP** (`src/storage/ftp_history.rs`, `src/metrics/ftp.rs`): `ftp-history.csv` gets
    a row whenever the FTP differs from its last row (at start, on a Settings save, after
    a hand edit, on an accepted suggestion). eFTP is read from
    `GET /athlete/0/wellness?fields=id,sportInfo` (the newest day's `Ride` entry), at
    most every 30 minutes while Home shows. A declined value is kept in `local.toml`.
  - **Planner** (`src/metrics/planner.rs`, `src/ui/screens/planner.rs`): candidates are
    library workouts with fixed lengths and power targets. Each free day gets the stress
    still to plan times its share of the minutes left; the pick is the unused workout
    that fits with the closest TSS, with a hard one (IF ≥ `hard_intensity_percent`) the
    day after another counted 50% of the share further away. The week's calendar is
    read first (`GET /events?category=WORKOUT`); days with a ride on it are left out.
    Sending lists the week again and posts only events whose `external_id`
    (`indoor-ride-plan-<date>`) isn't there to
    `POST /events/bulk?upsert=false&upsertOnUid=false&updatePlanApplied=false`.

### Between Phases 9 and 10 — Pedal start and the ride chart
- **Decisions (2026-12-16):** every ride waits for the rider to hold `start_rpm` (70) for
  `start_seconds` (2) before the clock starts, with the KICKR at the spiral resistance
  meanwhile; **Start now** starts it by hand. Cadence at 0 for `stop_seconds` (5) pauses
  the ride (low target, timer stop). Any pause carries on when the rider holds the start
  cadence, but after a pause by hand the cadence must first drop below it. Pedaling
  never takes control back from another app. Starting or carrying on ramps ERG from the
  rider's power over the spiral ramp time. Settings: `[pedaling]`. A workout ride shows
  the whole workout under the big numbers, with a marker and 5-second power behind it.
- **Status (2026-12-19):** done. Every step of `docs/pedal-start-and-chart.md` passed on the
  Mac.
- **Keychain prompts (2026-12-19):** macOS asked for the keychain on launch and on
  several screens, again after every rebuild. All secrets now share one keychain item
  (`Indoor Ride` / `secrets`, a JSON object by account name), read once per launch by one
  `Vault` the AI and uploads share; saves write the item before changing the copy, and
  the old one-item-per-secret entries move into it on first read. `tools/run-mac.sh`
  signs each build with a self-signed `Indoor Ride Developer` code-signing certificate so
  macOS's "Always Allow" survives rebuilds. Checked on the Mac (2026-12-19): it works.

### Phase 10 — Optional extras
- **OpenBikeControl** over Bluetooth instead of BikeControl's keyboard mode.
- **Packaged builds** (a macOS `.app` with the Bluetooth permission text, a Windows
  installer) if building from source gets tiresome.
- **Plan (2026-12-20):** both, OpenBikeControl first. BikeControl runs on the rider's
  iPhone or iPad (a Zwift Click or Play may join it later), so the app is the Bluetooth
  central and BikeControl the peripheral; the mDNS/TCP transport isn't used.
- **OpenBikeControl (2026-12-20):** `crates/ftms` reads Button State and writes App
  Information (written from the protocol spec, MIT, commit `fe4d0be`); the Sensors screen
  connects a controller like a strap, with the same link supervisor. Each new press (a
  button going down, not a repeat) reaches the ride screen as the ids it sent together;
  `[controller]` in `settings.toml` maps ids to the `[keys]` actions plus pause-only and
  resume-only. When one press sends several ids, gears mode prefers a shift, ERG an
  intensity change. Buttons act only during a ride. Check: `docs/phase10-openbikecontrol.md`.
  **Status (2026-12-20):** done. Every step passed on the Mac and the KICKR.
- **Mac app (2026-12-20):** `tools/package-mac.sh [--install]` builds `Indoor Ride.app`
  (icon, `NSBluetoothAlwaysUsageDescription`, signed like `tools/run-mac.sh` with
  identifier `org.indoor-ride.app`) and can copy it to `/Applications`. Check:
  `docs/phase10-mac-app.md`. The Windows installer waits until Windows is used.
  **Status (2026-12-20):** done. Every step of `docs/phase10-mac-app.md` passed on the
  Mac: keychain and Bluetooth asked once each, and not again after a rebuild.
- **Update script (2026-12-20):** `tools/update-mac.sh` pulls (fast-forward only), lists
  the new commits and runs `tools/package-mac.sh --install`. It stops while the app is
  running or the repository folder has uncommitted changes, and does nothing when nothing
  is new (`--force` rebuilds anyway).

The old Phase 9 (desktop shell) is gone: the app is native, so intervals.icu calls
aren't blocked the way they would be in a browser, and the Headwind replaces the
smart-plug fan idea.

## Reference projects and copied code
Copied MIT code keeps its license file and copyright line, and notes the commit it came
from.
- VeloDrive (https://github.com/babymastodon/velo-drive, MIT): its fake FTMS trainer,
  fake file system and virtual clock are the model for our test seams.
- Fiets (https://github.com/lyynsch/fiets, MIT, Tauri + React): Tauri-free Rust crates
  for FTMS control with reconnects (`crates/fiets-ftms`) and for `.mrc`/`.erg`/FIT
  workout import and FIT recording (`crates/fiets-workout`). Studied at commit
  `1cf6eaa`.
- OsmolControl (https://github.com/parapeth962/osmolcontrol, MIT): an FTMS command
  filter (`crates/bike-protocol`) and virtual-shifting physics (`crates/bike-gearing`).
  Studied at commit `aab7809`.
- Auuki (https://github.com/dvmarinoff/Auuki, AGPL-3.0): intervals.icu sync, and
  OpenBikeControl plus virtual shifting in `src/ble/obc/`. Read for ideas only; copying
  code would bring its license into the fork.
- python-garminconnect (https://github.com/cyberjunky/python-garminconnect, MIT).

## Out of scope
Multiple riders, other trainers, ANT+, treadmills and rowers, video, 3D worlds, racing,
social and multiplayer, achievements and careers, the mobile companion app, voice
control, Stream Deck, fan control, TrainingPeaks, deep analytics (intervals.icu covers
that), `.zwo`, and Linux as a riding platform.

## Decisions
Made 2026-12-13:
1. **Shorthand is the master saved format**; `.mrc` is for import and export only.
2. **Finished rides go to intervals.icu and Strava.** Drop TrainingPeaks and Garmin
   Connect upload. intervals.icu gets each ride directly, never through Strava, and only
   once (`docs/fuelplan-requirements.md`, 2026-12-14). FasCat gets rides from Strava, so
   rides skip Garmin Connect entirely.
3. **Private fixtures** stay in the gitignored `tests/fixtures/private/`; the repo stays
   public.
4. **Audio:** delete RustRide's audio and text-to-speech engine in Phase 0; add simple
   interval beeps in Phase 4.
5. **Fan:** no fan control in the app. The Wahoo KICKR Headwind runs on its own, so
   RustRide's MQTT fan code is deleted in Phase 0.
6. **Power limits:** a hard watt ceiling on everything; the 150% FTP cap only on
   targets the app makes up; steps above 150% are flagged, and long ones are errors.
   See "Power limits".
7. **Strava:** delete RustRide's client in Phase 0; write a small upload in Phase 7.
8. **No library database:** read the files at startup; SQLite only for the
   crash-recovery autosave; add a cache only if startup is slow.
9. **Tests** are required for code that controls the trainer, reads files or writes
   data, not for screen layout.
10. **Copied code:** fork neither Fiets nor OsmolControl. Copy Fiets' FTMS crate
    (Phase 1) and adapt its `.mrc`/`.erg` reader (Phase 2); adapt OsmolControl's command
    filter (Phase 1) and copy its shifting physics (Phase 8). `btleplug` stays at 0.11
    to match.

Accepted as proposed (no objection raised): remove `.zwo` in Phase 0; delete
out-of-scope modules outright (git history keeps them) rather than hiding them behind
feature flags; `settings.toml` instead of `settings.json`.

Open: none.
