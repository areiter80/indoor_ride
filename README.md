# Indoor Ride

A personal indoor-trainer app for one rider and one setup: a Wahoo KICKR (2018, v4) over
Bluetooth FTMS, a Zwift Cog, and a Bluetooth heart-rate strap. It runs on Windows and
macOS. It is a native Rust desktop app (egui, btleplug), forked from
[RustRide](https://github.com/ProvidenceIT/rust-ride) and cut down to what this setup
needs.

`PROJECT_BRIEF.md` has the scope and the build order. `CLAUDE.md` has the rules for
working on the code.

## Status

Done: Phase 1 (ERG control, fixed power and structured workouts, `.fit` ride files,
ridden on the KICKR), Phase 2 (a workout library of shorthand `.txt` files, with import
from `.mrc`, `.erg` and `.fit`), Phase 3 (library search: TSS, IF, NP, time in zones
and tags, with filters and sorting), Phase 4 (the big-numbers ride screen, ride keys for
BikeControl, ERG spiral protection, interval beeps, Ride Summary and Ride
History), Phase 5 (the workout builder: a shorthand editor with a live chart, fit to N
minutes and intensity ±N%), Phase 6 (optional AI features behind an on/off switch:
Claude writes or changes a workout in the builder, and sums up a workout ride against its
plan), Phase 7 (each saved ride uploaded to intervals.icu and Strava, with a retry
queue, and today's planned workout from intervals.icu), Phase 8 (virtual gears with a
grade you set, and rides that hold a heart rate) and Phase 9 (planning and fitness: a
plan-against-ride table and chart after each workout ride, an FTP history with
suggestions from intervals.icu's eFTP, and a weekly planner that sends a week to the
intervals.icu calendar), each checked on the Mac. Since then: rides wait for you to
pedal, pause when you stop, and a workout ride shows its chart with where you are
(`docs/pedal-start-and-chart.md`, checked on the Mac). Next: Phase 10, optional extras
(OpenBikeControl, packaged builds). Rides are tested on macOS; Windows builds but is
deferred.

## Before you ride

Only one app can control the trainer. Close the Wahoo app and Zwift, and turn off
BikeControl's own trainer connection (it can stay connected as a keyboard), before
connecting from this app.

## Build and run

1. Install Rust with [rustup](https://rustup.rs) (stable toolchain).
2. Install the platform build tools:
   - **Windows:** Visual Studio Build Tools with the "Desktop development with C++"
     workload.
   - **macOS:** the Xcode Command Line Tools: `xcode-select --install`.
3. Build and run:

   ```bash
   cargo run --release
   ```

### On the Mac: run it signed, so the keychain stops asking

The app keeps its keys in one keychain item, read once per launch. macOS asks you to
allow that read again whenever the app changes, and a plain `cargo run` build changes
after every `git pull`. Signing each build with your own certificate makes "Always
Allow" stick. Do this once:

1. Open **Keychain Access**, then **Keychain Access → Certificate Assistant → Create a
   Certificate…**
2. Name it `Indoor Ride Developer`, Identity Type **Self-Signed Root**, Certificate Type
   **Code Signing**, and click **Create**.

Then start the app with this instead of `cargo run --release`:

```bash
tools/run-mac.sh
```

The first time, macOS may ask to use the certificate (**Always Allow**) and once more
for the keychain (**Always Allow**, with your login password). After that it shouldn't
ask again, even after a pull. Without the certificate the script runs the app unsigned
and says so.

On macOS, the first scan asks for Bluetooth permission for the app you launched it from
(Terminal, iTerm or your editor). If you said no, turn it on in System Settings → Privacy
& Security → Bluetooth.

### On the Mac: an app in Applications

To start Indoor Ride from the Dock, Launchpad or Spotlight instead of a terminal, build
it as an app and copy it to Applications:

```bash
tools/package-mac.sh --install
```

Without `--install` it only builds `target/release/Indoor Ride.app`. It's signed with
the same certificate as `tools/run-mac.sh`, so the keychain's "Always Allow" carries
over. The app asks for Bluetooth for itself the first time it scans.

To update it later, quit Indoor Ride and run:

```bash
tools/update-mac.sh
```

It pulls the latest code, lists what's new and rebuilds and reinstalls the app. If
nothing is new it says so and stops (`--force` rebuilds anyway). It won't run while
Indoor Ride is open, or when files in the repository folder have uncommitted changes.
Your settings, workouts and rides are in the data folder, so an update doesn't touch them.

Linux is used only for CI. It needs `libdbus-1-dev` and `pkg-config` to build.

## Riding

1. **Sensors:** scan, connect the KICKR (and a heart-rate strap if you use one).
2. **Start a ride:** pick a fixed power in ERG, a ride in virtual gears, a ride that
   holds a heart rate, or a free ride (no ERG), or **Workouts** to choose a workout, see
   its steps and ride it in ERG.
3. **Pedal to start:** the clock starts once you hold 70 rpm for 2 seconds; until then
   the KICKR is at a light load so you can spin up. **Start now** (or Space) starts it
   by hand. If you stop pedaling for 5 seconds the ride pauses, and pedaling at 70 rpm
   carries on; after a pause by Space, slow down first, then pedal. Both ramp the load
   back up over 10 seconds. The rules are under `[pedaling]` in `settings.toml`.
4. **The ride chart:** a workout ride shows the whole workout under the big numbers,
   with a marker where you are and your power over the part you've ridden.
5. **End ride** (or E twice) ends it and saves it to `rides/`; the screen then shows the
   ride's totals. After a workout ride it also shows each step against the plan: time
   ridden, target, power, percent of target, heart rate and cadence, a chart of the
   plan with your power over it, and, for repeated efforts, how much your heart rate
   drifted per watt from the first round to the last.

## Planning and FTP

- **Today's workout** (Home): with intervals.icu on, Home shows today's planned rides.
  **Ride today's workout** downloads it into `workouts/intervals.icu/` and opens it in
  Workouts, so you can check the preview (and any step flagged above your steady max)
  before you press **Ride**. A ride of it is linked to the plan on intervals.icu, also
  after the app is closed and opened again. **Look again** asks intervals.icu again.
- **Plan a week** (Home): set the week's TSS target and the minutes you have each day.
  The planner picks library workouts that fit (fixed lengths and power targets only), no
  workout twice, avoiding hard days back to back, and gives each day a share of the
  target in proportion to its minutes. Change any day, then **Send to intervals.icu**:
  each ride goes on your calendar as a `VirtualRide` workout with its `.mrc` file. Days
  that already have a ride planned (from FasCat, say) and past days are left alone, and
  sending the same week again adds nothing twice. The starting values are under
  `[planner]` in `settings.toml`.
- **FTP:** with intervals.icu on, Home shows intervals.icu's eFTP when it's at least 2%
  above your FTP (`[ftp] suggest_above_percent`). **Use it** changes the FTP in
  `settings.toml`; **Not now** hides that estimate until it changes. Every FTP change,
  from either place, is added to `ftp-history.csv`, which **Settings** lists. The app
  never changes the FTP on intervals.icu.

The ride screen shows power, target, the time left in the step, heart rate and cadence in
big numbers, with the current cue and the next step. Its background is the colour of the
target's power zone. The computer and display stay awake while a ride is on.

Keys during a ride (BikeControl can send them as a Bluetooth keyboard; the window must be
in front):

| Key | Does |
|---|---|
| Space | Pause or resume |
| S | Skip to the next step |
| Up / Down arrow | Intensity +1% / −1% (50% to 150%; above 100% capped at the steady max); in a heart-rate ride, the target +1 / −1 bpm |
| Page Up / Page Down | Intensity +5% / −5%; in a heart-rate ride, the target +5 / −5 bpm |
| M | ERG or gears |
| Right / Left arrow | Shift to a harder / easier gear, in gears |
| = / - | Grade +0.5% / −0.5%, in gears |
| E, twice | End the ride and save it |
| D | Dismiss messages |

They're in `settings.toml` under `[keys]`. **Settings → Print key map** opens a page
listing them, for setting up BikeControl.

- **Gears** (a gear ride, M, and every free-ride step of a workout): the app works out
  the power a real bike would need in the current virtual gear at your cadence on a road
  of the grade you set, and holds it in ERG. A shift is felt at once; a change of
  cadence or grade moves the power by at most 100 W a second, and it never goes above
  the steady max. With 22 gears from 50x52 to 50x11 (a 2105 mm wheel), starting in gear
  10, 50x25, about 23 km/h at 90 rpm; the speed and distance recorded are the virtual
  bike's. The physical gear on the Zwift Cog doesn't matter. Back in ERG, the target
  ramps up from the power you were making over 10 seconds.
- **Heart-rate rides** hold a target heart rate: the trainer starts at 55% of FTP, and
  every 20 seconds the app compares your average heart rate with the target and moves
  the watts up 5 W at most (down 10 W at most), between 40% and 100% of FTP; within
  2 bpm of the target they stay. With no heart rate for 10 seconds the watts drop back
  to the start (if they were higher) and the screen says so. It needs a heart-rate
  strap.
- **Spiral protection:** in ERG, if cadence stays under 60 rpm for 3 seconds, ERG lets
  go and the trainer drops to a light resistance (10%) until you pedal at 70 rpm or more
  for 2 seconds; then ERG ramps back up.
- **Beeps:** three short beeps before each workout step changes, and a longer one on the
  change.

Pausing sends a low target, in any mode. Ending the ride or quitting the app sends a low
target and then releases the trainer, so another app can take it. A failed control write
is shown on the ride screen. If the Bluetooth link drops, the workout clock stops until
the app reconnects, then ramps back up.

**History** lists the rides in `rides/`, newest first, with riding time, average power,
NP, IF and TSS; click one for its summary. IF and TSS are at the FTP the ride was
recorded with.

`examples/workouts/` has two short workouts to try: `ERG check.mrc` (15 minutes) and
`Library check.txt` (13 minutes plus an open-ended step).

## Workouts

The library is the shorthand `.txt` files in the data folder's `workouts/` (subfolders
allowed). The grammar is in `PROJECT_BRIEF.md` under "Workout shorthand"; for example:

```
# Over-unders, for the description
Warmup
- 10m ramp 50-75%

Main Set 3x
# cue: Stay seated
- 4m 88-93% 90rpm
- 2m 55%

- lap 60%
```

On the Workouts screen, **Import files…**, **Import folder…** or dropping files on the
window imports `.mrc`, `.erg`, `.fit` and `.txt` files: each workout is written as
shorthand into `workouts/` and the file itself is kept in `workouts/originals/`. Files
put straight into `workouts/` in Finder or Explorer are listed as not imported yet, with
a button to import them. The import report lists every file that couldn't be imported
and why. `.erg` files in watts without an FTP ask which FTP they were written for.
Steps above the steady max (150% FTP by default) are flagged; one that stays above it
for longer than `power_limits.long_step_seconds` can't be imported or ridden.
**Export .mrc…** saves a workout for other apps and says what `.mrc` can't hold
(cadence, cues and repeat structure; bands become their midpoint). Workouts with an
open-ended or free-ride step can't be exported.

**New workout** opens the builder, and **Edit** opens the chosen workout in it (a
workout that can't be used too, to fix it). Type shorthand on the left; the chart, time,
TSS, IF, NP, tag and time in zones on the right follow as you type, and hovering a step
on the chart marks its line. A line that can't be read is red, with its message under
the editor; **Shorthand help** there lists the grammar. **Save** writes exactly what you
typed, comments included, and only once it reads: to the workout's own file, or to a new
file in the same folder if you change the name (the old one stays). If the file changed
on disk since you opened it, Save asks before replacing it. **Export .mrc…** works here
too. Leaving or quitting with unsaved changes asks first.

**Fit to N min** changes the workout's length: recoveries, warm-up, cool-down and
endurance steps (up to the top of zone 2, and free rides) change first, to between half
and double their length, and the harder intervals change only if that isn't enough.
Open-ended steps aren't counted. **Intensity ±N%** scales every target (watts too);
free rides stay as they are. Both rewrite only the step lines that change, round lengths
to 5 seconds, and can be undone with **Undo**.

The list is a table of each workout's time, TSS, IF, NP and tag at your FTP. Click a
header to sort by it (again to reverse). Filter by name, by a range of minutes, TSS or
IF (leave a box empty for no limit), or by tag. The preview adds the time in each zone.

To keep workouts apart by where they came from, put them in folders inside `workouts/`,
for example `workouts/TrainerRoad/` and `workouts/FasCat/`. Once any folder holds a
workout, a **Folder** menu above the list shows one folder at a time (with the folders
inside it), or **Not in a folder**, or **Any folder**. **Import folder…** keeps the
chosen folder's name, so importing a folder called `TrainerRoad` fills
`workouts/TrainerRoad/`. Workouts from **Get it** go in `workouts/intervals.icu/`. You
can also make folders and move `.txt` files between them in Finder, then click
**Refresh**; nothing else in the app keeps a workout's place.
The numbers come from the targets (a band counts at its midpoint); free-ride time and
open-ended steps aren't in TSS, IF, NP or zones, and a time with `+` has an open-ended
step. Tags go by where the stress is: Endurance or Recovery unless at least a quarter of
it is tempo or harder, otherwise the hardest-working band (Tempo, Sweet Spot, Threshold,
VO2 or Anaerobic). The zones and the sweet spot are in `settings.toml` under `[zones]`.
The preview also draws the workout: each step in its zone's colour, bands shaded across
their range, free rides hatched grey, and open-ended steps with a dashed edge.

## AI features (optional)

Off by default. While they're off, no AI control shows and the app makes no request to
Anthropic. Turn them on in **Settings → AI features**, then paste your own Claude API key
(from console.anthropic.com, under API keys) and **Save key**. The key is kept in the
macOS Keychain (the Windows Credential Manager on Windows), in one item, "Indoor Ride"
/ `secrets`, with the intervals.icu and Strava keys; never in the data folder,
`settings.toml` or the log; **Remove key** deletes it. Requests are billed to your Claude
Console account.

- **Ask Claude** in the builder: describe a workout, or paste one from a coach, and
  **Write it**. With a workout in the editor, Claude changes it as asked (**Change it**).
  Claude's workout goes into the editor like typed text, with **Undo**, and is read,
  charted and checked against the power limits before you can save it; if it doesn't
  read, Claude gets one try to fix it. Claude never writes a file.
- **Debrief from Claude** after a workout ride: two or three sentences on how the ride
  went against the plan. It sends the workout's steps and, for each, the time ridden and
  the average target, power, heart rate and cadence, with the ride's totals; not your
  name or the date.

The model is `claude-haiku-5-5`; set `model` under `[ai]` in `settings.toml` to use
another, such as `claude-sonnet-5-5`.

## Data

On first start the app asks for a data folder (suggested: `Documents/Indoor Ride`). It
holds plain files, so it can live in a synced folder:

- `settings.toml`: FTP, heart rate, weight, power limits, power zones, spiral
  protection, the virtual gears (`[gears]`), heart-rate rides (`[heart_rate_mode]`),
  ride keys, interval beeps, theme, whether the AI
  features are on (`[ai]`), FTP suggestions (`[ftp]`) and the planner's starting week
  (`[planner]`). The Settings screen edits the rider part and the AI switch;
  edit the rest by hand. The app reads the file again when you
  open **Start a ride** or **Workouts**, and a ride uses the settings it started with.
  Every key has a comment.
- `key-map.html`: the ride keys, written by **Settings → Print key map**.
- `ftp-history.csv`: each FTP change (`date,ftp_watts,source`), oldest first.
- `workouts/`: the workout library, as shorthand `.txt` files (see "Workouts"). A file
  that can't be read is listed with the reason. `workouts/originals/` keeps imported
  files as received.
- `rides/`: one `.fit` file per ride, named by start time and workout.

The app remembers where the data folder is in `local.toml` in the app-data folder:

- macOS: `~/Library/Application Support/com.rustride.RustRide/`
- Windows: `%APPDATA%\rustride\RustRide\data\`

Delete `local.toml` to be asked again. The first `settings.toml` takes the FTP from the
old `rustride.db` in the same folder, if there is one.

The same folder holds the log: `last-run.log` for the run now (or the last one), and
`previous-run.log` for the one before, so a restart after a problem doesn't lose it.

## Checks

CI runs these on Linux, Windows and macOS for every push and pull request:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo deny check licenses
cargo machete
```

## Credits and license

Based on [RustRide](https://github.com/ProvidenceIT/rust-ride) by Providence IT, released
under the MIT license. This fork keeps the MIT license.

The app's text is set in Atkinson Hyperlegible Next and Atkinson Hyperlegible Mono, by the
Braille Institute and others, under the SIL Open Font License 1.1: see
`assets/fonts/SOURCE.md` and `assets/fonts/OFL.txt`.
