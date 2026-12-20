# Phase 7 check on the Mac

The check that ends Phase 7: uploads to intervals.icu and Strava, and today's planned
workout from intervals.icu. About 45 minutes, with two short rides (about 5 and 3
minutes) at low power. **Nothing in this phase changes how the KICKR is controlled.**
Note what happens under each step, and the text the app shows when something differs.

**Result (2026-12-16):** every step passed on the Mac, with the real intervals.icu and
Strava accounts, including fuelplan's acceptance check.

Pull and run:

```bash
git pull
```

```bash
cargo run --release
```

## Before you start

- **intervals.icu API key:** on intervals.icu, open **Settings**, scroll to **Developer
  Settings**, and copy the **API Key** (generate one if there's none).
- **intervals.icu's Strava import stays off** (it has been since 2026-12-14). If it were
  on, a ride sent to both services would show on intervals.icu twice.
- **A Strava API application of your own.** Strava asks for a subscription before it lets
  you create one. At strava.com/settings/api, create an application: any name (for
  example "Indoor Ride"), category Training, any website (for example
  `http://localhost`), and **Authorization Callback Domain** `localhost`. Keep the page
  open: you need its **Client ID** and **Client Secret** (press **show**).
- **A short planned workout for today on intervals.icu**, for steps 9–11. On the
  intervals.icu calendar, add a workout to today: type Ride, name `Phase 7 check`, and in
  its description:

  ```
  - 3m 50%
  - 2m 60%
  ```

- Paste keys and secrets only into the app's Uploads screen, never into a file, a message
  or `settings.toml`.
- Only one app may control the trainer: close the Wahoo app and Zwift, and turn off
  BikeControl's own trainer connection, before the rides.

## Off by default

1. **Nothing shows while it's off.** Home has a fourth small button, **Uploads**. Open it:
   **intervals.icu** and **Strava** are both unticked. Back on Home, open **Workouts**:
   there's no "Today on intervals.icu" line.

## intervals.icu

2. **Turn it on:** Uploads → tick **intervals.icu** ("Save to use these." appears) →
   **Save**. The screen stays on Uploads.
3. **Not a key:** type `hello` in the API key field → **Save key**: "That isn't an
   intervals.icu API key: copy the whole key, with no spaces." Nothing is saved.
4. **A wrong key:** type `notarealkey123` → **Save key**: "Saving and checking the key…",
   then "intervals.icu refused that key, so it wasn't kept. Copy it again from
   intervals.icu." and "No key saved yet."
5. **Save the real key:** paste it → **Save key**. The field shows dots, never the key.
   "Key saved; intervals.icu accepted it." and "A key is saved." macOS may ask whether
   `rustride` may use the "Indoor Ride" item in your keychain: type your Mac password and
   choose **Always Allow**. (It asks again after each rebuild, once for each item the app
   uses: the intervals.icu key, the Strava client secret and the Strava connection.)

## Strava

6. **Client ID:** tick **Strava** and press **Save** with the Client ID field empty:
   "Strava needs the Client ID of your API application (step 1 below)." Type your Client
   ID → **Save**.
7. **Client secret:** paste the Client Secret into its field → **Save secret**: "Client
   secret saved in the keychain." and "A client secret is saved." **Connect Strava** is
   now enabled.
8. **Connect:** press **Connect Strava**. The browser opens Strava's page asking to let
   your application upload activities, while the app shows a spinner, "Waiting for you to
   allow Indoor Ride on Strava's page in the browser (up to 5 minutes)…", a link to the
   page in case the browser didn't open, and **Stop waiting**. Press **Authorize** on
   Strava's page: the browser shows "Strava answered. Go back to Indoor Ride…", and the
   app says "Strava connected: rides upload there from now on." and "Strava is
   connected."

## Today's planned workout

9. **It shows under Workouts:** open **Workouts**. Above the list: "Today on
   intervals.icu: Phase 7 check (5m)" with **Get it** and **Look again** (the length shows
   when intervals.icu gives one).
10. **Get it:** press **Get it**. The message reads "Saved as intervals.icu/….txt; it's
    shown below. A ride of it is linked to the plan on intervals.icu."
    and the workout is selected in the list, in a folder named `intervals.icu`. Check its
    steps: 3 minutes at 50%, 2 minutes at 60%. If it says "wasn't downloaded" or
    "couldn't be imported", note the whole message: that's the part of intervals.icu's
    API this app couldn't try before your check.

## Ride 1: the planned workout

11. **Ride it:** connect the KICKR and the strap and ride **Phase 7 check** to the end
    (about 5 minutes). On the end screen, under the totals, one line per service:
    "intervals.icu: uploading…" then "intervals.icu: uploaded" within a few seconds;
    "Strava: uploaded; Strava is making the activity…" then "Strava: uploaded" within
    about a minute. The status bar shows "Uploading a ride…" while it works.
12. **One copy on intervals.icu:** on the intervals.icu calendar, today has one new
    activity named **Phase 7 check** at the time you started, and the planned workout is
    shown as done by it (linked). No second copy arrives in the next few minutes.
13. **On Strava:** one new activity named **Phase 7 check**, marked as indoor (trainer).
14. **History:** Home → **History**: the ride's row has "intervals.icu ok, Strava ok" in
    the new **Uploads** column. Open it: the summary lists both as uploaded and has no
    **Upload now** button.

## Ride 2: offline, then quit and restart

15. **Offline:** start a fixed-power ride at a low wattage (ERG 100 W is fine). After a
    minute or two, turn the Mac's Wi-Fi off (Bluetooth stays on), then end the ride. The
    end screen shows "intervals.icu: not uploaded yet (couldn't reach intervals.icu: …);
    trying again in 30 seconds" (counting down), and the same for Strava. The ride itself is saved as
    usual.
16. **Quit while waiting:** with Wi-Fi still off, quit with Cmd+Q. The app closes within a few
    seconds (nothing can be sent).
17. **Restart:** turn Wi-Fi on, start the app again, and open **History**. Within about a
    minute ride 2's row says "intervals.icu ok, Strava ok" (open it to see the lines). On
    intervals.icu and Strava, ride 2 is there once, named **ERG 100 W** (or the wattage
    you rode).

## No second copy

18. **Upload again finds it:** quit the app, delete the upload list,

    ```bash
    rm ~/Library/"Application Support"/com.rustride.RustRide/uploads.json
    ```

    and start the app again. History: ride 1's Uploads cell is now empty. Open it: the
    summary has an **Upload now** button. Press it: within a minute it says
    "intervals.icu: already there" and "Strava: already there". intervals.icu and Strava
    still have one copy each.

## Disconnect, off again, and the log

19. **Disconnect Strava:** Uploads → **Disconnect**: "Strava disconnected." and "Strava
    isn't connected." On strava.com/settings/apps your application should no longer be listed (note it if
    it still is).
    Press **Connect Strava** again and authorize if you want Strava to keep getting your
    rides.
20. **Off again:** untick **intervals.icu** → **Save**. Workouts no longer shows "Today on
    intervals.icu". Tick it and **Save** again to leave uploads on.
21. **No keys in the log:** quit the app, open
    `~/Library/Application Support/com.rustride.RustRide/last-run.log` in TextEdit and
    search for the first 8 characters of your intervals.icu key and of your Strava client
    secret, and for `access_token` and `refresh_token`: none of them is there. Upload
    lines name the ride file, the service and the outcome only.

## fuelplan's acceptance check

22. From the fuelplan project, run its acceptance check on ride 1 (and ride 2 if you
    like). It passes when ride 1 has:
    - exactly one activity on intervals.icu for the ride;
    - type `VirtualRide` or `Ride`, with `trainer` true;
    - `source` `UPLOAD`, with no `_note`;
    - `icu_joules` above 0 (power came through);
    - `start_date` matching the start time in UTC;
    - `moving_time` close to the riding time;
    - `external_id` `indoor-ride-` and the start time in UTC, like
      `indoor-ride-20261216T014702Z`;
    - `device_name` "Indoor Ride";
    - optional: `paired_event_id` set to the planned workout's id.
