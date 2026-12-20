# The KICKR over FTMS

What this rider's Wahoo KICKR 2018 (v4) reports and how it behaves under this app's
control. Later phases depend on it: Phase 8 picks its shifting approach from the control
operations listed here. Fill in the blanks from the Phase 1 ride on the Mac.

- Firmware: 3.5.2
- Report read: 2026-12-14, on the Mac

## What the trainer reports

Connect the KICKR in **Sensors**. Under **What the trainer reported**, press **Copy** and
paste it here. The same lines are in the log.

```
Feature (0x2ACC): 0x00004003 0x0000e00c
Measures: average speed, cadence, power measurement
Accepts: resistance target, power target, indoor bike simulation parameters, wheel circumference, spin down control
Power range (0x2AD8): 0 to 2000 W in steps of 1 W
Resistance range (0x2AD6): 0.0 to 10.0 in steps of 0.1
```

What it measures, from Indoor Bike Data: speed (always sent), cadence and power. It
doesn't report total distance, expended energy, elapsed time or heart rate, so the app
works out distance from speed and energy from power, and heart rate comes from the strap.

## Control operations

From the report's "Accepts:" line. Request Control, Reset and Start or Resume are part of
FTMS control and have no feature bit; the app sends them whenever it rides in ERG.

| Operation (Control Point opcode) | Feature bit | Supported | Used for |
|---|---|---|---|
| Set Target Power (0x05) | power target | yes | ERG (Phase 1) |
| Set Target Resistance Level (0x04) | resistance target | yes | Spiral protection (Phase 4; Phase 4's resistance mode was replaced by gears in Phase 8) |
| Set Indoor Bike Simulation Parameters (0x11) | indoor bike simulation parameters | yes | Not used: the gears send power targets (Phase 8) |
| Set Wheel Circumference (0x12) | wheel circumference | yes | Speed and distance (not planned) |
| Spin Down Control (0x13) | spin down control | yes | Calibration (not planned) |

## Ranges

| Range | Minimum | Maximum | Step |
|---|---|---|---|
| Supported Power Range (0x2AD8), W | 0 | 2000 | 1 |
| Supported Resistance Level Range (0x2AD6) | 0.0 | 10.0 | 0.1 |

The command filter clamps every target to the power range as well as to the limits in
`settings.toml`. At 0–2000 W the range never binds: the settings' ceiling (800 W by
default) is lower.

The resistance range is 0 to 100 in the characteristic's raw units (0.1 each), so a Set
Target Resistance Level value fits the one-byte (uint8, 0.1 steps) field FTMS 1.0
defines for it. The app's resistance level is a percent of that range: 20% is 2.0 on the
KICKR, sent as 20.

The KICKR accepts both ways of doing virtual gears: power targets (power computed from
gear, cadence and grade) and simulation parameters (a scaled grade). Phase 8 uses power
targets: every one passes the command filter's power limits like any other target, and
the app's own physics decides how a gear feels, so it doesn't depend on how the KICKR
models a grade or on the physical gear on the Zwift Cog.

## Behavior

| Situation | What the KICKR did |
|---|---|
| ERG at 150 W for 10 minutes (2026-12-13) | Read 147–152 W at 55–92 rpm. Reported a steady 28 km/h whatever the cadence |
| ERG step change (for example 100 W to 200 W): time to settle | _ |
| Pause (the app sends the low target) | Passed (2026-12-14): went easy, and came back up on Resume |
| End of ride (low target, then Reset) | Passed (2026-12-14): went easy |
| Cmd+Q during a ride (the app ends the ride, then releases control) | Passed (2026-12-15) |
| Force Quit at 300 W in ERG (the app sends nothing) | Passed (2026-12-15); what it did on its own is still to note |
| How long after a Force Quit the Wahoo app could connect | _ |
| KICKR power cut mid-ride, then back on (the app reconnects and ramps up) | Failed at first (2026-12-15): unplugged 10 s, then never reconnected, because macOS forgets the KICKR once the link drops. With the app scanning until it finds it again: passed the same day, reconnected and the clock started again |
| Resistance mode at 20% (2.0), and a 5% shift | Worked (2026-12-15); how heavy it feels not noted |
| Spiral protection (under 60 rpm for 3 s): let go to 10%, then ramp back | Worked (2026-12-15); timings not noted |
| Gears: a shift at 90 rpm (a new power target at once) | Passed (2026-12-16) |
| Gears: stop pedalling (the target falls to 0 W at 100 W/s) | Passed (2026-12-16) |
| Gears: a reconnect (starts at the low target, then builds up) | Passed (2026-12-16) |
| Heart-rate ride: a 5 W step every 20 s | Passed (2026-12-16) |
