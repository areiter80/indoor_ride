# Phase 6 check on the Mac

The check that ends Phase 6: the optional AI features. The switch in Settings, the Claude
API key in the Keychain, Claude writing and changing a workout in the builder, and the
short debrief after a workout ride. About 30 minutes, most of it at the computer. Only
step 10 is a ride, a few minutes long, to get a debrief. **Nothing in this phase changes
how the KICKR is controlled.** Note what happens under each step.

**Result (2026-12-15):** every step passed on the Mac, with a real Claude API key.

Pull and run:

```bash
git pull
```

```bash
cargo run --release
```

## Before you start: an API key

The app uses your own Claude API key, billed to your Claude Console account. It can't
use a Claude.ai subscription or the `ant auth login` sign-in; it needs a key.

- Sign in at console.anthropic.com, open **API keys**, and create a key (name it
  "Indoor Ride"). Copy it: it starts with `sk-ant-`. The account needs some credit
  (**Billing**).
- Cost: with the default model, `claude-haiku-5-5`, a workout request or a debrief costs
  well under a cent.
- Paste the key only into the app's Settings screen. Don't put it in a file, a message or
  `settings.toml`.

## Off by default

1. **Nothing shows while it's off.** Settings: **AI features** is unticked, with "While
   AI features are off, nothing is sent to Anthropic and no AI controls show." under it,
   and there's no "Claude API key" section. Workouts → **New workout**: the right-hand
   column starts with the chart text; there's no "Ask Claude".

## The switch and the key

2. **Turn it on:** Settings → tick **AI features** ("Save to turn the AI features on."
   appears) → **Save**. The screen stays on Settings and a **Claude API key** section
   appears, naming the model, with "No key saved yet. …" under the key field.
3. **Not a key:** type `hello` in the key field → **Save key**: "That isn't a Claude API
   key: they start with sk-ant- and have no spaces." Nothing is saved.
4. **Save the key:** paste your key → **Save key**. The field shows dots, never the key.
   "Saving the key…", then "Key saved in the keychain." and the field empties.
5. **It's in the Keychain:** **Cancel** to go Home, then Settings again: "A key is saved
   in the keychain." macOS may first ask whether `rustride` may use the "Indoor Ride"
   item in your keychain (it asks again after a rebuild, as each build is a new program
   to macOS): type your Mac password and choose **Always Allow**. Optional: in the
   Keychain Access app, search "Indoor Ride"; the item's account is `claude-api-key`.

## Claude writes a workout

6. **From a plain request:** Workouts → **New workout**. The right-hand column starts
   with **Ask Claude**. Clear the editor if it has text in it (it should be empty), then
   type in the Ask Claude box:

   ```
   45 minutes: warm up, 4x4 minutes at 110% with 4 minutes easy between, cool down
   ```

   and press **Write it**. A spinner and "Claude is writing…" show, with **Stop
   waiting**. Within about half a minute the editor fills with shorthand, the name box
   gets a name, and the notice says "Claude wrote this. Check it before saving." (plus a
   sentence on any assumption Claude made). The chart and numbers show at once. Check
   the steps make sense, then **Save** it: it's a normal workout file in `workouts/`.
7. **Change it:** with that workout in the editor, ask:

   ```
   make the intervals 3 minutes and add a fifth one
   ```

   The button now says **Change it**. The editor's text is replaced and the name you
   saved stays. Press **Undo** (under Rescale): the text before Claude's change comes
   back. Leave the builder without saving (**Leave without saving**).
8. **From pasted workout text:** **New workout** again, and paste a workout from FasCat
   (or another coach's text, with zones like Z2 or sweet spot) into the Ask Claude box →
   **Write it**. The workout should keep the coach's structure and lengths, with zones
   turned into % of FTP, and the notice should say how it read them. Don't save it
   unless you want it: FasCat workouts stay out of the public repository either way,
   since only the data folder holds them.
9. **When Claude can't be reached:** turn Wi-Fi off, ask for any workout → after a few
   seconds (the app tries three times): "Claude couldn't write it: Couldn't reach Claude:
   …" in red, and the editor is unchanged. Turn Wi-Fi back on.

## The ride debrief

10. **A short workout ride.** Disconnect the Wahoo app, Zwift and BikeControl's own
    trainer connection first. Ask Claude for a test workout and save it:

    ```
    a 6 minute test: 2 minutes at 50%, 2 minutes at 80%, 2 minutes at 50%
    ```

    Connect the KICKR (Sensors) and ride it from Workouts. In the 80% step, press **Skip
    step** (S) after about a minute, then ride a minute of the last step and **End ride**
    (E twice). After the totals, **Debrief from Claude** shows "Asking Claude…", then
    two or three sentences that should mention the step cut short and the ride ended
    early. A fixed-power or free ride gets no debrief, and neither does a ride opened
    from History (its plan isn't saved).

## Off again, and the log

11. **Remove the key:** Settings → **Remove key**: "Key removed from the keychain."
    Workouts → **New workout** → ask for anything: "Claude couldn't write it: No Claude
    API key is saved. Add one in Settings."
12. **Turn it off:** Settings → untick **AI features** → **Save**. The app goes Home.
    The builder has no Ask Claude box and Settings has no key section. (Turn it on and
    save the key again whenever you want the features back.)
13. **The key isn't in the log:** open
    `~/Library/Application Support/com.rustride.RustRide/last-run.log` in TextEdit and
    search for `sk-ant`: nothing. Lines like "Claude answered: 1234 tokens in, 567 out"
    show each request.

If the workouts Claude writes aren't good enough, `model = "claude-sonnet-5-5"` under
`[ai]` in `settings.toml` (with the app closed) uses the larger model.
