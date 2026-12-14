# Phase 1 ride on the Mac

The check that ends Phase 1. Write what happens in the Behavior table in
`docs/kickr-ftms.md`. Steps 1–4 were done on 2026-12-14, apart from pause and how the
KICKR feels at the end, which are still to check.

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

   _(done: a 10-minute fixed-power ride; power held steady and no errors showed. Pause
   not tried yet: the rider was away from the keyboard.)_
4. **End the ride:** the screen shows where the file was saved, and the KICKR goes easy.
   _(done: the ride saved to `rides/`. How the KICKR felt at the end not checked: the
   rider was off the bike when ending.)_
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
