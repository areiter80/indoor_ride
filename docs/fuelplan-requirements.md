# Indoor ride app → intervals.icu: requirements from fuelplan

fuelplan sets daily carbohydrate and energy targets from training. It never talks to this app: it reads completed rides from the intervals.icu API. A ride counts only if it reaches intervals.icu directly, with power data. The 13 Dec test upload ("ERG 150 W") already meets requirements 1, 3, 4 and 5.

## Must

1. **Upload straight to intervals.icu** as a FIT file (`POST /api/v1/athlete/0/activities`, multipart field `file`, HTTP Basic auth with username `API_KEY` and the personal API key as the password). Never route rides through Strava: intervals.icu's API returns Strava-sourced activities as empty stubs, and those rides are lost.
2. **Exactly one copy per ride.** If the app also sends rides to Garmin Connect, check that the ride doesn't reach intervals.icu a second time through Garmin's sync. Two copies double-count the ride's energy.
3. **Cycling sport type.** The FIT session's sport must be `cycling` (sub-sport `indoor_cycling` or `virtual_activity`), so intervals.icu types the ride `VirtualRide` or `Ride`. Any other type isn't counted as a ride.
4. **Power every second, in watts, from the trainer.** fuelplan takes a ride's energy from intervals.icu's `icu_joules` (total mechanical work), which intervals.icu computes from the power stream. Without power, the ride falls back to a much rougher estimate.
5. **Correct UTC timestamps** (FIT timestamps are UTC). fuelplan places the ride on a day and in the meal schedule from `start_date`, converted to the athlete's timezone.
6. **Upload within 5 minutes of finishing.** fuelplan will check for new rides every 15–20 minutes and move the extra carbs to that day's remaining meals. A ride uploaded the next day is too late for that.
7. **No duplicate uploads on retry.** Give each ride a stable `external_id`, such as one built from its start time. Never re-upload a ride that went through. Before retrying after an error, list that day's activities (`GET /api/v1/athlete/0/activities?oldest=YYYY-MM-DD&newest=YYYY-MM-DD`) and check whether the `external_id` is already there.

## Should

8. **Pause the timer** during breaks (FIT timer stop/start events) rather than writing zero-power records, so `moving_time` is real riding time. fuelplan uses it as the session's duration for meal timing.
9. **Heart rate** from a paired strap, as now.
10. **Name the app as the recording device** in the FIT file's device info. The test upload shows up as "GARMIN HRM1" (the strap), which makes it hard to tell where a ride came from.
11. **A descriptive activity name**, for example the workout name.
12. Optional: **link the ride to the planned workout** for that day, if there is one (the activity's `paired_event_id`). fuelplan doesn't need this, because it matches completed and planned rides by sport and day.

## Not needed

- **Calories:** fuelplan ignores them for rides and uses work in kJ instead.
- **Intensity factor and training load:** intervals.icu computes these itself from the power stream and the FTP set in intervals.icu, so the app doesn't need to compute them.

## Acceptance check

After a test ride, `GET /api/v1/athlete/0/activities?oldest=<day>&newest=<day>` returns **exactly one** activity for it, with:

- `type` set to `VirtualRide` or `Ride`, and `trainer` set to `true`;
- `source` set to `UPLOAD` (not `STRAVA`), with no `_note` field;
- `icu_joules` greater than 0, and `icu_intensity` filled in;
- `start_date` matching the real start time in UTC;
- `moving_time` close to the actual riding time;
- its `external_id` (requirement 7) and the app's name as `device_name` (requirement 10).

## Where this app stands

_Added by this project (2026-12-14). The text above is fuelplan's, unchanged._

| # | Requirement | Status |
|---|---|---|
| 1 | Upload straight to intervals.icu | Done 2026-12-16 (Phase 7): the `.fit` goes to `POST /api/v1/athlete/0/activities` with the rider's API key, checked against intervals.icu's current API docs. |
| 2 | Exactly one copy | The app uploads to intervals.icu and Strava, never Garmin Connect. Since 2026-12-14 intervals.icu imports from Garmin Connect only (its Strava import is off), so an app ride reaches intervals.icu once, through the app's own upload. A second copy would come only from a Garmin device also recording the ride, or from uploading the app's `.fit` to Garmin Connect by hand: don't do either. |
| 3 | Cycling sport type | Done: session and laps are `cycling` / `indoor_cycling`. |
| 4 | Power every second | Done: one record a second with the KICKR's power. A second with no fresh reading (none for 3 s) has no power value, not 0. |
| 5 | UTC timestamps | Done; the activity's local time uses the Mac's time zone. Checked 2026-12-14: `start_date` 23:47:41Z for a ride started at 17:47 local. |
| 6 | Upload within 5 minutes | Done 2026-12-16 (Phase 7): the upload starts when the ride is saved; offline, it's retried after 30 s, 1, 2, 5, 10, then every 15 minutes, also after a restart. |
| 7 | No duplicates on retry | Done 2026-12-16 (Phase 7): `external_id` `indoor-ride-YYYYMMDDTHHMMSSZ` from the start time in UTC; the day's activities are checked for it before every upload. |
| 8 | Pause the timer | Done 2026-12-14: pauses and lost links are timer stop/start events, and no records are written while paused. Checked: the pause shows as elapsed 978 s against 932 s recording. |
| 9 | Heart rate | Done. |
| 10 | Name the app | Done 2026-12-14: "Indoor Ride" as the File ID's and the creator Device Info's product name (manufacturer `development`). Checked: intervals.icu's `device_name` is "Indoor Ride", taken from the file. |
| 11 | Activity name | Done 2026-12-16 (Phase 7): the ride's title (workout name, or "ERG 150 W") as `name`. |
| 12 | Link to the planned workout | Done 2026-12-16 (Phase 7): a ride of today's planned workout, fetched with **Get it**, is uploaded with its `paired_event_id`. |

**fuelplan's acceptance check (2026-12-14),** run from the fuelplan project on the
manual upload of the 17:47 "ERG check" ride: exactly one activity; `VirtualRide`,
`trainer` true; `source` `UPLOAD` with no `_note`; `icu_joules` 92,594 and
`icu_intensity` 65.1 at intervals.icu's FTP of 175 W; `start_date` 23:47:41Z, matching
17:47 local; elapsed 978 s against 932 s recording (the pause); `device_name` "Indoor
Ride". Everything a manual upload can meet passes. The activity name, `external_id` and
the upload within 5 minutes wait for Phase 7.

**fuelplan's acceptance check after Phase 7 (2026-12-16)** passed on rides uploaded by
the app itself (`docs/phase7-sync.md`, step 22): each ride once on intervals.icu, typed as
a ride with `trainer` true, `source` `UPLOAD` with no `_note`, `icu_joules` above 0, the
right `start_date` and `moving_time`, `external_id` `indoor-ride-…Z`, `device_name`
"Indoor Ride", and the planned workout's ride linked to its plan.
