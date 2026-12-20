# Phase 2 check on the Mac

The check that ends Phase 2: the workout library, importing, and riding a workout that
uses what's new (a band, repeats, cues, an open-ended step and a free-ride step). Note
what happens under each step.

**Result (2026-12-15):** steps 1–6 passed on the Mac. Step 7, the `Library check` ride,
was skipped at the rider's choice, so the open-ended step and the free-ride minute
weren't ridden on the KICKR then. They were ridden in Phase 4's check on 2026-12-15
(`docs/phase4-ride.md`), and passed.

**Before riding:** quit the Wahoo app fully, close Zwift, and turn off BikeControl's
trainer connection. Only one app can control the KICKR. Then pull and run:

```bash
git pull
```

```bash
cargo run --release
```

1. **The old workout file:** Home → **Workouts**. `ERG check.mrc`, copied into
   `workouts/` in Phase 1, is listed as not imported yet. Press **Import them**. The
   report says 1 imported; `ERG check` appears in the list, and in Finder the `.mrc`
   is now in `workouts/originals/` with `ERG check.txt` in `workouts/`. Click it: 15m, 6
   steps, and the steps listed on the right.
2. **Import a file:** **Import files…** → choose `examples/workouts/Library check.txt`
   from the repo folder. It appears in the list as 13m + laps. Click it: 10 steps,
   "Over-unders (2 times)", the cues in quotes above their steps.
3. **Drag and drop:** drag any `.mrc` from Finder onto the window. It's imported the
   same way. Drag the same file again: the report says 1 already in the library, and
   no copy appears.
4. **TrainerRoad library:** **Import folder…** → choose the folder with your
   TrainerRoad `.mrc` files. The report counts what was imported and lists every file
   that wasn't, with the reason. If any failed, send a screenshot of the report. Check
   two or three workouts' steps against TrainerRoad. Workouts with steps above your
   steady max (150% FTP unless you changed it) show in amber, with the step named on the
   right; that's expected for sprint workouts.
5. **Export:** choose `ERG check`, press **Export .mrc…** and save it to the Desktop.
   The screen says where it went and that cues and cadence are left out if the workout
   had any. Exporting `Library check` says it can't, because of its open-ended step.
6. **Private test files (optional):** copy 10–20 of the TrainerRoad `.mrc` files into
   `tests/fixtures/private/` in the repo folder (git ignores it, so they're never
   committed), then run this; it should pass and print how many it imported:

   ```bash
   cargo test --lib the_private_fixtures -- --nocapture
   ```

7. **Ride `Library check` in ERG (13 minutes plus the open-ended step):** connect the
   KICKR in Sensors, then Workouts → `Library check` → **Ride in ERG**.
   - The warm-up ramps from 45% to 65% of your FTP over 4 minutes.
   - At 4:00 the cue "Settle in just under threshold" shows, and the KICKR holds the
     middle of 85–90%: 87.5% of your FTP. Then 100% for a minute (with its cue), then
     55%, and the three steps again.
   - At 10:00, the open-ended step: 60% of FTP and its cue. The screen says
     "open-ended, … so far; press Skip step to move on" and counts up; the step doesn't
     end on its own. Ride it for about a minute, then press **Skip step**.
   - The free-ride minute: the screen says "Free ride: the trainer holds the easy low
     target", and the KICKR drops to 50 W for the minute. Resistance mode comes in
     Phase 4.
   - The cool-down ramps from 55% to 45%; then the screen says the workout is complete
     and the KICKR holds 50 W until you press **End**.
   - The ride saves to `rides/` as `… Library check.fit`, with one lap per step as
     ridden.
