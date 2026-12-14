# Phase 1 ride on the Mac

The check that ends Phase 1. Write what happens in the Behavior table in
`docs/kickr-ftms.md`. Steps 1–3 and 9 are done (the ride was on 2026-12-13). Still to
do: the Space check in step 3, how the KICKR feels at the end (step 4), and steps 5–8.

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
   whenever the rider pedalled. It shows no paused time, so the Space check is still
   to do. The app now logs every Pause, Resume and End in `last-run.log`.)_
4. **End the ride:** the screen shows where the file was saved, and the KICKR goes easy.
   _(the ride saved. Still to check: how the KICKR feels at the end. The rider was off
   the bike when they pressed End.)_
5. **Structured workout:** copy `examples/workouts/ERG check.mrc` into the data folder's
   `workouts/`, press Refresh, then Ride.
   - Targets change at 5, 7, 9, 11 and 13 minutes.
   - Try **Skip step** once.
6. **Link drop:** unplug the KICKR for about 10 s mid-ride, then plug it back in. The
   screen says the connection is lost and the clock stops. After it reconnects, power
   ramps back up over about 10 s.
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
   test.
9. **intervals.icu:** upload one `.fit` by hand and check that power, cadence, heart rate
   and laps look right.
   _(done 2026-12-13 with the 10-minute ride, uploaded with the upload button. That file
   came from the build before the `.fit` summary fix, so glance at the next upload too.)_
