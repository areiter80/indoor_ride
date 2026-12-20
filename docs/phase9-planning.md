# Phase 9 check on the Mac

The check that ends Phase 9: the plan-against-ride debrief after a workout ride, the FTP
history and the eFTP suggestion, and the weekly planner sending a week to intervals.icu.
One short workout ride, about 20 minutes on the bike. This phase doesn't change how the
KICKR is controlled. Note what happens under each step, and the text the app shows when
something differs.

Pull and run:

```bash
git pull
```

```bash
cargo run --release
```

## Before you start

- Only one app can control the trainer. Close the Wahoo app and Zwift, and turn off
  BikeControl's own trainer connection: BikeControl should only act as a keyboard.
- Wear the heart-rate strap.
- intervals.icu must be on, with its key saved (**Uploads**).
- Write down your FTP; step 3 changes it for a moment.

## 1. FTP history

1. Open **Settings** and scroll to the bottom. **FTP history** lists one row: today,
   your FTP, `settings`.
2. In the data folder, `ftp-history.csv` has the same row under
   `date,ftp_watts,source`.

## 2. The debrief after a workout ride

Ride a short workout with a repeated block, for example this one (paste it into the
builder and save it as `Phase 9 check`):

```text
Warmup
- 5m 55%

Main Set 3x
- 2m 85%
- 1m 55%

Cooldown
- 3m 50%
```

1. Ride it in ERG. In the second round of the main set, press **Skip** (or its key)
   during the 85% step.
2. Let it finish, or end it in the cooldown.
3. The ride end screen shows, under the totals, **Planned and ridden**: "N of M steps
   done", a chart of the plan with your power as a line over it, and a table with each
   step's time ridden, target, power, percent of target, heart rate and cadence.
   - The skipped step reads "X of 2:00 (skipped)".
   - If you ended in the cooldown, it reads "(ride ended)".
   - A line under the chart starts "Heart-rate drift, Main Set": the heart rate in the
     first and last rounds and the change per watt.
4. The ride uploads as usual.

## 3. The eFTP suggestion

intervals.icu shows a suggestion only when its eFTP is at least 2% above your FTP, so
this step lowers your FTP for a moment. Find your eFTP on intervals.icu (Fitness page,
or the power curve) first.

1. In **Settings**, set the FTP 10% below the eFTP and **Save**. FTP history gets a row.
2. Go to Home. Within a few seconds a box says "intervals.icu estimates your FTP at X W
   (yours: Y W)" with **Use X W** and **Not now**.
3. Press **Not now**. The box goes. Quit the app and start it again: no box.
4. Quit the app. In `~/Library/Application Support/com.rustride.RustRide/local.toml`,
   delete the `declined_eftp_watts` line. Start the app: the box is back.
5. Press **Use X W**. The box says "Your FTP is now X W (was Y W)…"; press **OK**. The
   FTP at the top right is X W. FTP history's newest row is X W, `intervals.icu eFTP`.
6. Set your FTP back to the one you wrote down, if X isn't what you want. That's another
   row: every change is kept.

## 4. Plan a week

1. Home → **Plan a week**. It opens on next week, with the target and minutes from
   `[planner]` in `settings.toml` (350 TSS; Tuesday, Wednesday and Friday 60 minutes,
   Saturday and Sunday 90).
2. Days with a ride already on your intervals.icu calendar (FasCat, say) read
   "Already planned: …" and get nothing. Past days read "past".
3. Change the target or a day's minutes: the week is planned again. Change one day's
   workout by hand, and set one to **Rest**. "Planned: TSS … of …" follows.
4. **Send to intervals.icu.** It says "N rides added to your intervals.icu calendar."
5. On intervals.icu, the calendar shows each ride on its day as a Virtual Ride workout
   with its steps and load. Nothing else on the calendar changed.
6. Press **Send to intervals.icu** again: "That week was already on your intervals.icu
   calendar; nothing was added." No ride is there twice.
7. Optional: on the day of one of them, **Workouts** shows it under today's planned
   workouts.

Delete the planned rides on intervals.icu afterwards if you don't want them.

## Result

**Result (2026-12-16):** every step passed on the Mac.
