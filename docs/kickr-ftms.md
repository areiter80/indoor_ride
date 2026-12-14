# The KICKR over FTMS

What this rider's Wahoo KICKR 2018 (v4) reports and how it behaves under this app's
control. Later phases depend on it: Phase 8 picks its shifting approach from the control
operations listed here. Fill in the blanks from the Phase 1 ride on the Mac.

- Firmware: _(from the Wahoo app, after updating)_
- Date checked: _

## What the trainer reports

Connect the KICKR in **Sensors**. Under **What the trainer reported**, press **Copy** and
paste it here. The same lines are in the log.

```
(paste here)
```

## Control operations

From the report's "Accepts:" line. Request Control, Reset and Start or Resume are part of
FTMS control and have no feature bit; the app sends them whenever it rides in ERG.

| Operation (Control Point opcode) | Feature bit | Supported | Used for |
|---|---|---|---|
| Set Target Power (0x05) | power target | _ | ERG (Phase 1) |
| Set Target Resistance Level (0x04) | resistance target | _ | Resistance mode (Phase 8) |
| Set Indoor Bike Simulation Parameters (0x11) | indoor bike simulation parameters | _ | Grade mode, shifting alternative (Phase 8) |
| Set Wheel Circumference (0x12) | wheel circumference | _ | Speed and distance (not planned) |
| Spin Down Control (0x13) | spin down control | _ | Calibration (not planned) |

## Ranges

| Range | Minimum | Maximum | Step |
|---|---|---|---|
| Supported Power Range (0x2AD8), W | _ | _ | _ |
| Supported Resistance Level Range (0x2AD6) | _ | _ | _ |

The command filter clamps every target to the power range as well as to the limits in
`settings.toml`.

## Behavior

| Situation | What the KICKR did |
|---|---|
| ERG step change (for example 100 W to 200 W): time to settle | _ |
| Pause (the app sends the low target) | _ |
| End of ride (low target, then Reset) | _ |
| Cmd+Q during a ride (the app ends the ride, then releases control) | _ |
| Force Quit at 300 W in ERG (the app sends nothing) | _ |
| How long after a Force Quit the Wahoo app could connect | _ |
| KICKR power cut mid-ride, then back on (the app reconnects and ramps up) | _ |
