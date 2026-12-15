# Phase 5 check on the Mac

The check that ends Phase 5: the workout builder. Writing a workout in shorthand with the
chart and numbers updating as you type, problems marked on their line, saving, editing
an existing workout, fitting a workout to a length, changing its intensity, Undo,
`.mrc` export, and the chart in the Workouts preview. About 20 minutes at the computer.
**No ride and no trainer:** nothing in this phase changes how the KICKR is controlled.
Note what happens under each step.

**Result (2026-12-15):** every step passed on the Mac, including ⌘Q with unsaved
changes (step 12).

Pull and run:

```bash
git pull
```

```bash
cargo run --release
```

## A new workout

1. **Start one:** Home → **Workouts** → **New workout**. The editor is empty, with a
   faint example in it. Under it: "No steps yet. A step is a line like "- 10m 60%"."
   Beside it: "The chart and numbers show once the workout reads." **Save** is greyed
   out; hovering it says why. Press **Shorthand help** under the editor: the grammar,
   one example per line. Press it again to close it.
2. **Type it:** click in the editor and type this (the blank lines too):

   ```
   # Builder check
   Warmup
   - 10m ramp 50-70%

   Main Set 4x
   - 5m 95%
   - 3m 55%

   Cooldown
   - 5m 50%
   ```

   The chart and numbers appear once the first step reads, and change as you type.
   At the end: "47m, 10 steps", "TSS 50, IF 0.80, NP … W at an FTP of … W. Tag:
   Threshold.", and the zones: Z1 19m30s, Z2 7m30s, Z4 20m. The chart: the warm-up
   ramp, four 95% blocks between recoveries, and the cool-down.
3. **The chart and the editor:** hover over the second block on the chart. A tooltip:
   "Step 2: 5m 95% (… W, from 18:00)" (steps are numbered as written, so every
   95% block is step 2), and line 6 is shaded in the editor.
4. **A problem:** on line 7, delete the `%` of `55%`. The line turns red, the message
   under the editor starts "Line 7: "55" isn't a target like 75%, …", the chart is
   replaced by "The chart and numbers show once the workout reads.", and Save is greyed
   out. Put the `%` back: the chart returns.
5. **Save:** type `Builder check` in **Name**. The line under it says "Saves as
   workouts/Builder check.txt." Press **Save**: "Saved to workouts/Builder
   check.txt." and "Saved" beside the buttons. Press **Back**: Workouts, with `Builder
   check` selected and its chart in the preview. **Open folder** and open `Builder
   check.txt` in TextEdit: exactly what you typed, comment and blank lines included.
   Close it.

## Fitting and intensity

6. **Fit to a length:** select `Builder check` → **Edit**. **Fit to** shows 47 min. Set
   it to 40 (click it and type, or drag) and press **Fit**: "Fitted to 40
   minutes: recoveries, warm-up, cool-down and endurance steps ×0.74; key intervals
   unchanged." Lines 3, 7 and 10 now read `7m20s ramp 50-70%`, `2m15s 55%` and
   `3m40s 50%`; the `5m 95%` line, the comment and the headers are as they were.
   The length reads 40m. Press **Undo**: back to 47m and the text you typed.
7. **When the easy steps aren't enough:** Fit to 30: "… ×0.50, key intervals ×0.82.",
   with the 95% steps now `4m10s`. **Undo**. Fit to 20: a red line "Can't fit it: 20
   minutes would change the key intervals to less than half their length; this
   workout fits into 24 to 94 minutes", and nothing in the text changes.
8. **Intensity:** **Intensity** shows +5%. Press **Apply**: "Every target 5% harder.",
   the targets read `52.5-73.5%`, `99.8%`, `57.8%` and `52.5%`, and TSS 55, IF 0.84.
   **Undo**. Set it to −10% and Apply: every target 10% easier. **Undo**.
9. **Save under a new name:** change the name to `Builder check 40`. The line under it:
   "Saves as a new workout, workouts/Builder check 40.txt; workouts/Builder check.txt
   stays as it is." Fit to 40, then **Save**: "Saved as a new workout, …". **Back**:
   both workouts are in the list, 47 and 40 minutes.

## Safety nets

10. **A file changed behind the builder's back:** select `Builder check` → **Edit** and
    leave it open. In Finder, open `Builder check.txt` in TextEdit, change the comment
    on line 1, save and close it. Back in the app, change `- 5m 50%` to `- 6m 50%` and
    press **Save**: an amber line, "workouts/Builder check.txt has changed since you
    opened it: another app, a sync or a text editor wrote it. Save anyway to replace it
    with this, or don't save and compare them first.", with **Save anyway** and **Don't
    save**. Press **Don't save**: the file keeps TextEdit's change. Press **Save** again,
    then **Save anyway**: the file now holds the builder's text.
11. **Export .mrc:** still in the builder, press **Export .mrc…** and save it to the
    Desktop: "Exported to …/Builder check.mrc." with what `.mrc` can't hold, if
    anything. Delete the file afterwards if you like.
12. **Leaving with unsaved changes:** add a line `- 1m 60%` at the end. "Unsaved
    changes" shows in amber. Press **Back**: "Leave without saving your changes?" with
    **Leave without saving** and **Keep editing**. Press **Keep editing**. Close the
    window with its red button: "Quit without saving your changes?". Press **Keep
    editing** again. Now press ⌘Q and **note whether it asks or quits straight away**
    (if it quits, the line you added is lost; that's what this step is checking). If
    it's still open, press **Quit without saving**: the app closes. Start it again.

## Existing workouts

13. **One of yours:** Workouts → a workout from a subfolder (`tr/`, `fascat/` or
    `garmin/`) → **Edit**. The line under the name says "Saves as workouts/tr/…" (its
    own folder). Fit it to a length you'd actually ride: the recoveries, warm-up and
    cool-down change and the hard intervals don't, unless the message says otherwise.
    **Undo**, then **Back**: no question, because nothing changed.
14. **A broken file:** in TextEdit, add the line `- ten minutes` to the end of `Builder
    check 40.txt` and save it. In Workouts press **Refresh**: it's listed in red with
    "Can't be used: line 11: …". Press **Edit**: the builder opens with line 11 in red.
    Delete the line and **Save**. Back in Workouts it's listed normally.
15. **The chart in the preview:** click through a few workouts. Each preview has the
    chart above its numbers. `Library check`: the free-ride minute hatched grey, the
    open-ended step with a dashed edge and "lap", time marks only up to the lap, and
    the end reads "13:00+".

Delete `Builder check` and `Builder check 40` from `workouts/` in Finder when you're
done, if you don't want them.

Send a screenshot of the builder with `Builder check` open, and your notes, especially
for step 12 (⌘Q).
