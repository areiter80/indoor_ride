# Handoff: personal indoor trainer app

Context carried over from Andrew's claude.ai planning chat (Nov–Dec 2026).
Read this first, then `PROJECT_BRIEF.md` and `CLAUDE.md`.

## Status
- Planning done. No app code written yet.
- `tools/garmin_pull.py` is written and tested against sample data only. It has
  not yet been run against a real Garmin account.

## Decisions made after PROJECT_BRIEF.md was written

1. **Base changed from VeloDrive to RustRide**
   (https://github.com/ProvidenceIT/rust-ride). `PROJECT_BRIEF.md` and `CLAUDE.md`
   still describe VeloDrive's TypeScript layout and must be rewritten for RustRide
   before building. Hardware, formats, features and safety rules carry over.
   - RustRide is a native Rust desktop app (egui UI, SQLite storage) for Windows,
     macOS and Linux. It already has .mrc/.erg/.zwo import, ERG mode, FIT/TCX/CSV
     export, Strava/TrainingPeaks/Garmin Connect activity upload, ANT+ support and
     voice alerts.
   - Missing for this project: intervals.icu sync, .fit workout import, a text
     workout builder, virtual shifting, and the rest of the brief's feature list.
   - Being native removes the brief's Phase 9 problems (intervals.icu blocking
     browser calls, reaching a smart plug on the local network).
   - License: README and Cargo.toml say MIT, but the repo has no LICENSE file and
     names no copyright holder. Andrew is aware; fine for personal use.
   - Mostly AI-written around January 2026; quiet since March apart from CI fixes
     (last commit 2026-10-08). Treat the fork as ours to maintain.

2. **Plain-text workout shorthand** (modeled on intervals.icu's workout text) is
   *proposed* as the master saved format, with .mrc only for import/export,
   because shorthand can hold cadence targets and coaching cues. Not yet confirmed
   by Andrew.

3. **FasCat workouts come in through Garmin Connect.** FasCat (CoachCat) sends
   workouts to Garmin, Wahoo, Hammerhead, Zwift and Rouvy, with no file export or
   API. Andrew chose to pull them from Garmin automatically with
   python-garminconnect (MIT, unofficial; Garmin's Training API is push-only and
   business-only, and the Personal API appears not to cover workouts).
   `tools/garmin_pull.py` converts each workout to shorthand text. Fallbacks if
   Garmin breaks it: paste FasCat's text into the builder (AI behind the switch),
   or paste it into intervals.icu and use the Phase 6 sync.

4. **Controller:** BikeControl (iPhone, paid) acts as a Bluetooth keyboard, which
   replaced the phone-remote idea. OpenBikeControl over Bluetooth is a later
   option.

## Open items
- **Ponytail review of `tools/garmin_pull.py`** — five findings, none fixed yet.
  Line numbers refer to the file as delivered.
  1. Must fix: rescheduled workouts leave stale files (L342-343). After the
     schedule loads, delete saved files dated inside the pulled window, then save.
  2. Must fix: step notes without digits go into the step line, so a note like
     "Ramp up the cadence" turns the step into a ramp (L182-186). Always write
     notes as a `# cue:` line above the step.
  3. Should fix: no test. Add `--self-test` that converts one built-in sample.
  4. Should fix: about 20 unneeded lines: `--all-sports`, `--tokens`, the
     heart-rate and distance branches, the fraction guess (L119-120), the
     `_seen` set, the `__future__` import.
  5. Nice to have: only re-prompt for the password on
     `GarminConnectAuthenticationError` (L266), not on network errors.
- **First real Garmin run:** check the schedule response layout and whether
  FasCat sends watts or % FTP. Raw JSON is saved in `garmin_workouts/raw/`.
- **Rewrite** `PROJECT_BRIEF.md` and `CLAUDE.md` for RustRide.
- **Decide** whether to remove RustRide's .zwo support (Andrew never uses .zwo).
- **Install Ponytail** in Claude Code for reviews:
  `/plugin marketplace add DietrichGebert/ponytail`, then
  `/plugin install ponytail@ponytail`, then a new session.

## Reference projects (study, don't copy)
- Auuki (https://github.com/dvmarinoff/Auuki, AGPL-3.0): intervals.icu sync, and
  OpenBikeControl plus virtual shifting in `src/ble/obc/`. AGPL — read for ideas
  only; copying code would bring its license into the fork.
- VeloDrive (https://github.com/babymastodon/velo-drive, MIT): its fake FTMS
  trainer, fake file system and virtual clock are a good model for testing
  trainer control without hardware.
- python-garminconnect (https://github.com/cyberjunky/python-garminconnect, MIT).

## Suggested first prompt
"Read HANDOFF.md, PROJECT_BRIEF.md and CLAUDE.md. Explore the RustRide code, then
propose rewritten PROJECT_BRIEF.md and CLAUDE.md for this fork. Don't change any
code yet."
