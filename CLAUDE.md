# CLAUDE.md

Personal indoor-trainer app forked from VeloDrive. Read `PROJECT_BRIEF.md` for full
scope and build order. Work one phase at a time; don't start the next phase until the
current one is tested and the user has ridden it.

## Hardware
- Wahoo KICKR 2018 (v4) over Bluetooth FTMS only. No ANT+. No other trainers.
- Zwift Cog: one physical gear. Virtual shifting is done in this app, not the trainer.
- Only one app may control the trainer. Remind the user to disconnect Wahoo app,
  Zwift, or BikeControl's own trainer connection before riding.

## Formats
- Primary workout format: `.mrc` (% of FTP). Builder saves `.mrc`.
- Also import `.erg` (convert watts to % FTP on import) and `.fit`.
- Ride history: `.fit`.
- Never add `.zwo` support.

## Architecture rules
- Keep VeloDrive's structure: framework-free logic in `web/src/core/`, Bluetooth and
  file access behind the interfaces in `web/src/ports/`, UI in `web/src/ui/`.
- New format codecs go in `core/` beside the existing ones, converting to and from the
  internal workout model.
- Config-driven: tunable values (thresholds, gear table, zones, HR-mode limits) live in
  `settings.json`, not in code.
- AI code lives in one module behind the AI on/off setting. With AI off, no AI UI
  renders and no network call to Anthropic is possible.
- The AI returns workout shorthand text only; it is always parsed and previewed by the
  normal builder before saving.

## Secrets and data
- Never commit, log, or write API keys (Claude, intervals.icu) to the data folder.
- TrainerRoad workout files are personal; test fixtures stay out of any public repo.
- Keep the MIT LICENSE and VeloDrive copyright notice.

## Testing
- Every feature needs unit tests (vitest) using VeloDrive's fake FTMS trainer, fake
  file system and virtual clock. No real hardware needed for tests.
- Run `npm run typecheck`, `npm run test`, and `npm run test:e2e` before calling a
  phase done.
- For anything that changes trainer control (ERG, spiral protection, shifting, HR
  mode), give the user a short checklist to verify on the real KICKR.

## Safety on the bike
- Clamp every power target to a configurable max (default 150% FTP for steady
  targets) except intervals explicitly written higher.
- Any trainer-control change must fail safe: on error or lost connection, drop to
  low resistance, never high.
