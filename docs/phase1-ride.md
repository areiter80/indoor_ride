# Phase 1 ride on the Mac

The check that ends Phase 1. Write what happens in the Behavior table in
`docs/kickr-ftms.md`. Steps 1–4 and 9 are done (2026-12-13 and 14). Still to do:
steps 5–8.

**Before riding:** quit the Wahoo app fully, close Zwift, and turn off BikeControl's
trainer connection. Only one app can control the KICKR. Then pull and run:

```bash
git pull
```

```bash
cargo run --release
```

1. **Data folder:** accept the suggested folder; the FTP at the top right is yours.
   _(done)_
2. **Connect:** in Sensors, connect the KICKR and the strap. Copy the trainer report.
   _(done; it's in `docs/kickr-ftms.md`)_
3. **Fixed power, 10 minutes:** Start a ride, set 150 W, press **Ride in ERG**.
   - Power holds near 150 W as your cadence changes.
   - Space drops to the low target (50 W); Space again goes back to 150 W.

   _(done 2026-12-13: 10 min 17 s at 150 W. The saved file reads 147–152 W at 55–92 rpm
   whenever the rider pedalled. The Space check passed on 2026-12-14.)_
4. **End the ride:** the screen shows where the file was saved, and the KICKR goes easy.
   _(done 2026-12-14: the ride saved and the KICKR went easy.)_
5. **Structured workout:** copy `examples/workouts/ERG check.mrc` into the data folder's
   `workouts/`, press Refresh, then Ride.
   - The first 5 minutes ramp up slowly; then the target changes at 5, 7, 9, 11 and 13
     minutes, easing into each new target over a few seconds.
   - Try **Skip step** once.
   - At 15 minutes the screen says the workout is complete and the KICKR holds 50 W
     until you press End.
   - The saved file has one lap per step as you rode it (the skipped step's lap ends at
     the skip), and one for any riding after the workout ended.
6. **Link drop:** unplug the KICKR for about 10 s mid-ride, then plug it back in. The
   screen says the connection is lost and the clock stops. The app keeps retrying, with
   longer gaps the longer the KICKR is gone, so reconnecting can take up to about 40 s
   after the KICKR has started up again. Then it asks for control, starts at 50 W and
   ramps back up to the target over about 10 s. If instead the screen says the trainer
   took control away, press Resume, and note it.
7. **Cmd+Q during an ERG ride:** the KICKR goes easy, a `.fit` appears in `rides/`, and
   the Wahoo app can connect afterwards.
8. **Force quit at 300 W:** ride fixed power at 300 W, then run this from another
   Terminal window. Note what the KICKR does on its own, and for how long. Stop pedalling
   if it stays hard.

   ```bash
   pkill -9 rustride
   ```

   The fixed-power box only goes up to 150% of FTP. If it won't reach 300, use its
   highest value, or raise `steady_max_percent_ftp` in `settings.toml` just for this
   test. No `.fit` is saved for this ride: the app is killed before it can save.
9. **intervals.icu:** upload one `.fit` by hand and check that power, cadence, heart rate
   and laps look right.
   _(done 2026-12-13 with the 10-minute ride, uploaded with the upload button. That file
   came from the build before the `.fit` summary and pause fixes, so glance at the next
   upload too, ideally a ride with a pause in it. Check that intervals.icu types it as a
   ride on a trainer, that its moving time leaves out the pause, and whether it shows
   "Indoor Ride" as the device.)_
