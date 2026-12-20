# Phase 10a: BikeControl over Bluetooth (OpenBikeControl): check on the Mac

Until now BikeControl drove the ride by pretending to be a keyboard, so the app's window
had to be in front. Now the app can also connect to BikeControl over Bluetooth with the
OpenBikeControl protocol: BikeControl on the iPhone or iPad shows up on the Sensors
screen as a **Controller**, and its buttons work during a ride whether or not the app's
window has the keyboard. Keyboard mode still works as before. A Zwift Click or Play
connected to BikeControl later goes through the same path.

## What the buttons do

The `[controller]` section of `settings.toml` (in the data folder) says what each
OpenBikeControl button does, with the same action names as `[keys]`. The defaults:

| BikeControl sends | Ride action |
|---|---|
| 0x01 Shift Up / 0x02 Shift Down | shift up / down (gears mode and free-ride steps) |
| 0x30 Increase / 0x31 Decrease Difficulty | intensity +1% / -1% (+1 / -1 bpm in a heart-rate ride) |
| 0x32 Skip Interval | skip step |
| 0x33 Pause | pause (only pauses) |
| 0x34 Resume | resume or start (only resumes) |
| 0x38 Change Mode | switch ERG / gears |

Grade, intensity ±5%, end ride and dismiss messages have no button by default; give them
one in `settings.toml` (for example `grade_up = [0x10]` for Up), or set
`pause_resume = [0x33]` to make the Pause button toggle. One button id may do one action.

BikeControl can send several actions for one physical button (for example Shift Up,
Increase Difficulty and Select together). The app then does one thing: in gears mode a
shift, in ERG an intensity change; otherwise the first action it knows. Holding a button
down counts as one press.

The app tells BikeControl which buttons it uses each time it connects, so BikeControl
may show only those.

## Before you start

Pull and run:

```bash
git pull
```

```bash
tools/run-mac.sh
```

- Only one app can control the trainer. Close the Wahoo app and Zwift, and turn off
  BikeControl's own trainer connection.
- On the iPhone or iPad, open BikeControl and set its connection to the trainer app to
  OpenBikeControl over Bluetooth. Keep BikeControl open and in front, with the screen on:
  iOS stops a background app's Bluetooth advertising from being seen by a Mac. Note
  the names BikeControl uses for these settings, so this page can say them exactly.
- Your settings.toml is rewritten with the new `[controller]` section the next time
  you save Settings; until then the defaults above apply.

## 1. Connect

1. Open **Sensors** and scan. BikeControl appears under **Found** as
   *(its name)* **— Controller**.
2. Click **Connect**. It moves to **Connected** and says **Connected**.
3. Connect the KICKR too. Both are listed.

## 2. Buttons in an ERG workout

1. Start a short workout in ERG. Stay off the pedals.
2. Press BikeControl's Resume (or the button you gave Resume): the ride starts at once,
   without waiting for pedaling.
3. Press Increase Difficulty: the intensity goes to 101% and the target rises 1%. Press
   Decrease Difficulty: back to 100%.
4. Press a button that sends both Shift Up and Increase Difficulty (if your BikeControl
   setup has one): in ERG the intensity goes up 1%, nothing else.
5. Press Skip Interval: the next step starts.
6. Press Pause: the ride pauses (low load). Press Pause again: it stays paused. Press
   Resume: it carries on, ramping up.
7. Click another app so the Indoor Ride window loses the keyboard. Press Increase
   Difficulty: it still works.

## 3. Buttons in gears

1. Press Change Mode: the ride switches to gears.
2. Press Shift Up and Shift Down: the gear changes, and the load with it.
3. Press the button that sends both Shift Up and Increase Difficulty: in gears it shifts
   up, and the intensity stays the same.
4. Press Change Mode again: back to ERG, ramping to the target.

## 4. Dropping and reconnecting

1. Turn Bluetooth off on the phone (or close BikeControl) for 10 seconds, then turn it
   back on (or reopen it, OpenBikeControl on).
2. The Sensors screen shows the controller **Reconnecting…**, then **Connected**.
3. The buttons work again, and the ride and the KICKR were not affected meanwhile.

## 5. End and disconnect

1. End the ride with the keyboard (E twice). Buttons do nothing on the end screen.
2. On **Sensors**, click **Disconnect** on the controller. It's removed, and the KICKR
   stays connected.

Note anything that differs, with the text the app shows. The log,
`~/Library/Application Support/com.rustride.RustRide/last-run.log`, has a line
`Controller pressed [..]` for each press, which shows exactly which button ids
BikeControl sent.

## Result (2026-12-20)

Every step passed on the Mac and the KICKR, with BikeControl on the iPhone: connecting,
the buttons in ERG and in gears (one action per press, the mode deciding), Pause and
Resume, working while another app had the keyboard, reconnecting, and disconnecting.
