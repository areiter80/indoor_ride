# Phase 3 check on the Mac

The check that ends Phase 3: each workout's numbers (time, TSS, IF, NP, time in zones,
tag), sorting, and filters. Nothing here changes how the trainer is controlled, so no
ride or trainer is needed. Note what happens under each step.

**Result (2026-12-15):** all eight steps passed on the Mac, and the TSS and IF of the
TrainerRoad workouts compared matched TrainerRoad's.

Pull and run:

```bash
git pull
```

```bash
cargo run --release
```

1. **The table:** Home → **Workouts**. The list is now a table: Name, Time, TSS, IF,
   NP, Tag. Above it: "N of N workouts, at an FTP of …", with your FTP. A workout that
   can't be used is in red with blank numbers; one with steps above the steady max is
   in amber.
2. **Known numbers:** `ERG check` and `Library check` are in % of FTP, so their TSS and
   IF don't depend on your FTP:
   - `ERG check`: 15m, TSS 12, IF 0.69.
   - `Library check`: 13m+ (the `+` is the open-ended step), TSS 11, IF 0.75, tag
     Threshold. Click it: the preview says "TSS 11, IF 0.75, NP … W at an FTP of … W.
     Tag: Threshold.", then Z1 6m, Z2 2m, Z3 2m and Z4 2m, then two grey notes: the
     free-riding minute isn't counted, and lap steps aren't.
3. **Against TrainerRoad:** pick three TrainerRoad workouts of different kinds (an
   endurance ride, a sweet spot or threshold workout, a VO2 workout) and compare TSS and
   IF with what TrainerRoad shows for them. Note any that differ by more than 2 TSS or
   0.02 IF, with the workout's name.
4. **Tags:** look down the Tag column. Do the tags match what the workouts are (TR's
   sweet spot workouts as Sweet Spot, VO2 ones as VO2, long easy rides as Endurance)?
   Note any that look wrong, with the name and what you'd call it.
5. **Sorting:** click **Time**: shortest first, with a ⏶ by the header. Click it again:
   longest first (⏷). Try **TSS**, **IF**, **NP**, **Tag** and **Name**. Workouts
   without numbers always sort to the bottom.
6. **Filters:**
   - Type part of a name in "Filter by name": only matching workouts stay. A folder name
     works too.
   - Minutes `45` to `75`: only workouts from 45 to 75 minutes (open-ended steps not
     counted).
   - TSS `50` to (empty): TSS 50 and above. IF (empty) to `0.75`: IF 0.75 and below.
   - Tag: choose **Sweet Spot**: only sweet spot workouts.
   - Type `abc` in a box: a red line says it isn't a number, and that box is ignored.
   - **Clear** empties them all and keeps the sort.

   The count above the table follows each filter.
7. **A new FTP:** Home → **Settings**, raise FTP by 10 W, **Save**, then **Workouts**.
   The line above the table shows the new FTP; NP goes up by the same share; TSS and IF
   stay the same for workouts in % of FTP (most of them), and change for workouts saved
   in watts. Set the FTP back and **Save**.
8. **Optional, the zones in `settings.toml`:** open `settings.toml` in the data folder.
   It has a new `[zones]` section, written by step 7's Save. Change
   `sweet_spot_percent_ftp` to
   `[84, 97]`, save the file, press **Refresh**: workouts between 84% and 88% now count
   as sweet spot, so some Tempo or Threshold tags may change. Put it back to `[88, 94]`.

Send a screenshot of the table sorted by TSS, and of the preview of one workout.
