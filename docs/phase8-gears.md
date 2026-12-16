# Phase 8 check on the Mac

The check that ends Phase 8: virtual gears (a gear ride, a free-ride step in a workout,
and switching with M), the grade keys, rides that hold a heart rate, and that pause, end
and a reconnect still fail safe. Three rides, about 40 minutes on the bike, mostly easy.
**This phase changes how the KICKR is controlled.** Note what happens under each step,
and the text the app shows when something differs.

**Result (2026-12-16):** every step passed on the Mac, on the KICKR.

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
- The physical gear on the Zwift Cog doesn't matter: the app sets the load in ERG.
- The rides upload to intervals.icu and Strava like any other. Delete them there
  afterwards if you don't want them.

## Settings and keys

1. **The settings file:** Home → **Settings** → **Save** (no changes). Open
   `settings.toml` in the data folder: the `[resistance]` section is gone, and there are
   `[gears]` (one 50 chainring, 22 cogs from 11 to 52, `start_gear = 10`) and
   `[heart_rate_mode]` sections, each key with a comment. `[keys]` has
   `grade_up = "Equals"` and `grade_down = "Minus"`. Check `weight_kg` under `[rider]`:
   the gears use it.
2. **Key map:** **Settings → Print key map**. The page lists "Shift up (harder gear)",
   "Shift down (easier gear)", "Grade up (in gears)" (=), "Grade down (in gears)" (-)
   and "Switch ERG / gears" (M). If you want grade on the bars, set two BikeControl
   buttons to = and -.
3. **Start a ride:** connect the KICKR and the strap in **Sensors**, then **Start a
   ride**. Under Fixed power there are now **Gears** (**Ride in gears**) and **Heart
   rate** (a box with 130 bpm and **Ride to heart rate**).

## Ride 1: a gear ride, about 12 minutes

**Start a ride** → **Ride in gears**.

4. **The screen:** the line under the tiles says "Gears: gear 10 of 22, grade 0.0%,
   … km/h", the middle tile says GEAR 10, and the background is neutral (no zone
   colour). The keys line lists Shift (Right / Left arrow) and Grade (= / -).
5. **Settle in:** pedal at about 90 rpm. Within a few seconds the power settles at what
   gear 10 needs on the flat: about 80–100 W, depending on your weight. The speed shows
   about 23 km/h. Note the power you see.
6. **Shifting:** Right arrow three times, a second or two apart: each shift is felt at
   once, the gear number goes up and so do the speed and the power. Left arrow three
   times: back to gear 10, easier at once. Does a shift feel like a real gear change?
   Is one gear a good step?
7. **Cadence:** in gear 10, spin up to about 110 rpm for 10 seconds: the power rises
   smoothly over a second or two, not in a jump. Back to 90 rpm: it comes back down.
8. **Grade:** = four times: "grade 2.0%". Over a few seconds the pedals get heavier and
   the power rises, at the same cadence. - eight times: "grade -2.0%", lighter than the
   flat. = four times: back to 0.0%.
9. **Coasting:** stop pedalling for 5 seconds: the speed shows 0.0 km/h and the trainer
   goes light. Pedal again: the power builds back up over a couple of seconds.
10. **Pause:** Space. The trainer goes easy at once; the line says "Paused: the trainer
    holds an easy … W." Shift once (Right arrow) while paused. Space to resume: the
    power starts from what you make and moves to the new gear's power within a couple of
    seconds.
11. **The steady max (optional, a short hard effort):** shift to gear 18 or more, grade
    = to 4%, and push hard for 5 seconds. The power never goes above your steady max
    (150% of FTP by default). Shift down and settle.
12. **End:** E twice. The trainer goes easy at once, then lets go. The summary's
    distance is the virtual bike's (about 23 km/h × the riding time in gear 10).

## Ride 2: a workout with a free-ride step, about 8 minutes

13. **The workout:** Home → **Workouts** → **New workout**, and type:

    ```
    - 2m 50%
    - 2m freeride
    - 2m 60%
    ```

    Save it as `Gears check`. Then ride it.
14. **In ERG:** step 1. Right arrow and = do nothing (the keys line doesn't list Shift or
    Grade). M: "Gears: gear 10 of 22…", the target tile says GEAR. M again: "ERG: ramping
    up, now … W" for 10 seconds, from the power you were making to the target.
15. **The free-ride step:** at step 2 the line says "Free-ride step in gears: gear 10 of
    22, …". Shift and change the grade: as in ride 1. At step 3, ERG ramps up from your
    power to 60% over 10 seconds.
16. **Spiral protection** (it should be as in Phase 4): in step 3, slow to about 50 rpm
    for 3 seconds: the message "Cadence under 60 rpm: ERG let go…". Back to 70 rpm or
    more for 2 seconds: ERG ramps back.
17. **Reconnect in gears:** before the workout ends, press M (gears) and pedal. Unplug
    the KICKR for 10 seconds, then plug it back in. The clock stops with the red
    "connection lost" message; when it reconnects the trainer starts easy and the power
    climbs back to the gear's within a few seconds. End the ride (E twice).

## Ride 3: a heart-rate ride, about 20 minutes

Choose a target about 10–15 bpm above your heart rate when spinning easily (for example
130). **Start a ride** → set the box → **Ride to heart rate**.

18. **The start:** the trainer holds 55% of FTP; the line says "Heart rate: target …
    bpm, holding … W." The keys line says "Target heart rate: Up arrow / Down arrow for
    1 bpm, Page Up / Page Down for 5 bpm."
19. **Slow steps:** pedal steadily for 5 minutes. Every 20 seconds at most, the watts
    move: up by 5 W at most while you're below the target, down by 10 W at most above
    it, and not at all within 2 bpm. Do the steps feel small enough? Does it settle, or
    hunt up and down? Note the watts it settles at.
20. **Moving the target:** Page Up twice (+10 bpm): the line shows the new target, and
    the watts climb 5 W at a time. Page Down twice: back, and the watts come down.
    Up arrow once: +1 bpm.
21. **No heart rate:** take the strap off and hold it away from you for 20 seconds.
    About 13 seconds after the last reading, the watts drop to the start (55% of FTP) if
    they were higher, and a red message says "No heart rate for 10 s: holding … W until
    it's back. Check the strap." Put the strap back: the message goes, and the watts
    start moving again about 20 seconds later.
22. **Gears and back:** M: gears, as in ride 1; the heart rate doesn't move anything. M
    again: ERG ramps back to the watts it was holding.
23. **End:** E twice: the trainer goes easy, then lets go.

## Afterwards

24. **intervals.icu:** the three rides arrived, each once. The gear ride's speed and
    distance look like a road ride at about 23 km/h, not the KICKR's steady 28 km/h.
25. **Wahoo app:** quit Indoor Ride and open the Wahoo app: it can connect to the KICKR
    (nothing still holds control).

Tell Claude what happened under each step, especially how the shifts, the grade and the
heart-rate steps felt.
