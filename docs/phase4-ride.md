# Phase 4 check on the Mac

The check that ends Phase 4: the big-numbers ride screen, the ride keys and BikeControl,
resistance mode and shifting, intensity, ERG spiral protection, interval beeps, keeping
the display awake, and Ride Summary and Ride History. It also rides `Library check`,
the ride skipped in Phase 2 (step 7 of `docs/phase2-library.md`). Two rides, about 30
minutes on the bike. Note what happens under each step.

**Result (2026-12-15):** every step passed on the Mac, including the `Library check`
ride. Fixed afterwards: the ended-ride screen still showed "ERG: no target in force."
and the "Workout complete" message once the ride was over.

**Before you start:**

- Only one app can control the trainer. Close the Wahoo app and Zwift, and turn off
  BikeControl's own trainer connection: BikeControl should only act as a keyboard.
- Turn the Mac's sound up: the beeps play on the current output.
- For step 5, set the display to turn off soon: System Settings → Lock Screen → "Turn
  display off on power adapter when inactive" → 2 minutes. Put it back afterwards.

Pull and run:

```bash
git pull
```

```bash
cargo run --release
```

## Off the bike

1. **The key map:** Home → **Settings**. Under **Ride keys**, the eleven keys:
   Space pause/resume, S skip step, Up/Down arrow intensity ±1%, Page Up/Page Down
   intensity ±5%, Right/Left arrow shift up/down, M ERG or resistance mode, E end the
   ride (pressed twice), D dismiss messages. Press **Print key map**: the browser opens `key-map.html` from the data
   folder, a page to print or keep open while you set up BikeControl. Press **Save**:
   `settings.toml` now has `[spiral]`, `[resistance]`, `[keys]` and `[sound]` sections
   with comments (the defaults applied before that too).
2. **BikeControl:** set its buttons to send the keys on the key-map page, at least
   pause, skip, intensity up and down, shift up and down, mode and end. On a Mac
   keyboard, Page Up and Page Down are fn+↑ and fn+↓. If BikeControl can't send one of
   the keys, change it in `[keys]` in `settings.toml` and restart the app; note which.
   Keys go to the window in front, so click the Indoor Ride window once before riding.
   Keys held with ⌘, Ctrl or Option are ignored (⌘Q still quits), and holding a key
   down doesn't repeat it.
3. **Ride History:** Home → **History**. Your earlier rides, newest first, with date,
   name, riding time, average power, NP, IF and TSS. Click one: its summary (riding
   time, average and normalized power, IF, TSS, work in kJ, max power, heart rate,
   cadence). **Open folder** shows `rides/` in Finder. Compare one ride with
   intervals.icu: average power, NP and work should be close to intervals.icu's (IF and
   TSS use the app's FTP, which may differ from intervals.icu's).

## Ride 1: a fixed power, about 12 minutes

Sensors: connect the KICKR and the heart-rate strap. Home → **Start a ride** → a fixed
power around 60–70% of your FTP (for example 150 W) → **Ride in ERG**.

4. **The screen:** big tiles for power, target, step time, heart rate and cadence. From
   where you ride, can you read them? The background is the colour of the target's
   zone (zone 1 grey, 2 blue, 3 green, 4 amber, 5 orange, 6 red, 7 purple), and the
   line under the tiles says "ERG: zone N, Name."
5. **Awake:** don't touch the keyboard, mouse or BikeControl for 3 minutes. The display
   should stay on. Optional, in Terminal during the ride (it lists "Riding a workout"):

   ```bash
   pmset -g assertions | grep -i riding
   ```

6. **Intensity:** Up arrow: the line adds "Intensity 101%." and the target goes up 1%. Down arrow: back
   to 100% (the intensity note goes). Page Up twice: 110%. Page Down twice: 100%. Note
   how quickly the KICKR follows.
7. **Resistance mode and shifting:** M. The background turns neutral grey, the target
   tile says RESISTANCE 20%, and the line "Resistance mode: 20%, shift to change it."
   The KICKR now holds a resistance level, so power follows how hard you pedal. Right arrow
   twice: 30%, heavier. Left arrow once: 25%. Note how heavy 20% feels, and whether 5% a shift is a
   good step. Then M again: "ERG: ramping up, now … W" for 10 seconds, from the power you
   were making to the target. (In ERG, Left and Right arrow do nothing.)
8. **Spiral protection:** in ERG, slow right down to about 50 rpm, or stop pedalling.
   After 3 seconds under 60 rpm: a message "Cadence under 60 rpm: ERG let go. Pedal at
   70 rpm or more to bring it back.", the line says "Spiral protection", and the KICKR
   drops to a light resistance (10%). Pedal at 70 rpm or more for 2 seconds: the message
   goes and ERG ramps back up over 10 seconds. Note how long the KICKR took to let go,
   and whether it was easy to get back up to 70 rpm.
9. **Pause is easy in any mode:** Space: PAUSED, and "Paused: the trainer holds an easy
   50 W." Space again: riding. Now M (resistance mode), then Space: still "holds an easy
   50 W", and the KICKR goes easy. Space, then M to return to ERG.
10. **End from the keys:** E: "End the ride and save it? Press E again, or …". Press D:
    it's called off. Then E, E: the ride ends and saves, the KICKR goes easy and is
    released. In place of the live tiles, the ride's totals as read back from the saved
    file. **Back to Home** → **History**: this ride is at the top.

## Ride 2: `Library check`, about 15 minutes

Home → **Workouts** → `Library check` → **Ride in ERG**.

11. **Beeps and the steps:** three short beeps before each step change and a longer,
    higher one on the change, the first at 3:57–4:00.
    - The warm-up ramps from 45% to 65% of FTP over 4 minutes (grey, then blue).
    - At 4:00 the cue "Settle in just under threshold", and the KICKR holds 87.5% of
      FTP (green). Then 100% for a minute with its cue (amber), then 55% (grey), and the
      three steps again.
    - At 10:00 the open-ended step: 60% of FTP, its cue, and "Open-ended step: press S or
      Skip step to move on." The step time counts up and the step doesn't end on its
      own. Ride it for about a minute, then press S. A skip doesn't beep.
    - The free-ride minute is now resistance mode: "Free-ride step: resistance 20%, shift
      to change it." Shift with the Right and Left arrows. Beeps before the cool-down, then ERG ramps from
      your power up to 55% over 10 seconds.
    - The cool-down ramps from 55% to 45%, then a beep, the workout is complete, and the
      KICKR holds 50 W until you end the ride (E, E).
    - The ride saves to `rides/` as `… Library check.fit` with one lap per step as
      ridden, and the summary shows. It's at the top of **History**.

Upload both rides to intervals.icu by hand, as before.

Send screenshots of the ride screen in ERG (with its zone colour), in resistance mode,
and of the summary after a ride, with your notes for steps 6–8.
