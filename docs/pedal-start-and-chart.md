# Pedal start, auto-pause and the ride chart: check on the Mac

Two changes made after Phase 9, both checked on the KICKR before Phase 10:

- **Pedal start and auto-pause.** Every ride waits for you: the clock starts once you
  hold 70 rpm for 2 seconds, with the KICKR at a light load (the spiral resistance,
  10%) until then. If you stop pedaling for 5 seconds, the ride pauses (low target, a
  timer stop in the `.fit`), and pedaling at 70 rpm for 2 seconds carries on. After a
  start or a pause, ERG ramps from your power to the target over the spiral ramp time
  (10 s).
- **Ride chart.** A workout ride shows the whole workout under the big numbers, with a
  marker where you are and your power (5-second average) over the part you've ridden.

One short workout ride, about 15 minutes on the bike. Note what happens under each step,
and the text the app shows when something differs.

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
- Have a short workout in the library with at least three steps, one of them 5 minutes
  or longer (for example `Ride` with `- 3m 55%`, `- 5m 85%`, `- 3m 55%`).

## 1. Waiting to start

1. Connect the KICKR, pick the workout and start it. Stay off the pedals.
2. The screen says **START PEDALING: the clock starts at 70 rpm**, the clock stays at
   0:00, and the mode line says the trainer is at a light load (10% resistance).
3. Spin the pedals slowly (under 70 rpm): the load is light and the clock doesn't move.
4. Spin up to 70 rpm or more: about 2 seconds later the clock starts, and the load ramps
   up to the first step's target over about 10 seconds, without a jump.

## 2. The ride chart

1. Under the big numbers, a chart shows the whole workout, with a marker line at the
   start.
2. As you ride, the marker moves right and your power is drawn behind it.
3. Press **S** to skip the rest of a step: the marker jumps to the next step and the power
   line starts again there, with a gap over the part you skipped.

## 3. Auto-pause

1. During a step, stop pedaling and let the cranks stand still.
2. About 5 seconds after the cranks stop, the ride pauses: the screen says
   **PAUSED: pedal at 70 rpm to carry on**, the clock stops and the load goes light.
3. Pedal back up to 70 rpm: about 2 seconds later the clock carries on and the load ramps
   up to the target over about 10 seconds.

## 4. Pause by hand

1. While pedaling at 70 rpm or more, press **Space**. The ride pauses and stays paused
   while you keep pedaling: pedaling only carries on after you slow down.
2. Slow below 70 rpm, then speed back up to 70 rpm or more: the ride carries on with a
   ramp, as in step 3.
3. Pause with **Space** again, then press **Space** to carry on by hand: it carries on at
   once.

## 5. Start now and ending while waiting

1. End the ride (**E** twice) and start the workout again. While it waits, press
   **Space** (or click **Start now**): the clock starts without pedaling.
2. End that ride, start once more and, while it's still waiting, end it (**E** twice):
   the KICKR goes back to free resistance and the screen says nothing was recorded.

## 6. A ride file

1. Ride a few minutes with one auto-pause, then end the ride.
2. On intervals.icu, the ride's time starts when you started pedaling, not when you
   pressed start, and the pause shows as a stop.

## Settings

The rules are in `settings.toml` under `[pedaling]`: `wait_to_start`, `auto_pause`,
`start_rpm` (70), `start_seconds` (2) and `stop_seconds` (5).

## Result

2026-12-19: every step passed on the Mac.
