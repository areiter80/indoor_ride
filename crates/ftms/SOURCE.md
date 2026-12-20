# Source

This crate is a copy of `crates/fiets-ftms` from Fiets
(https://github.com/lyynsch/fiets), commit `1cf6eaa`, under the MIT license in
`LICENSE` (Copyright (c) 2023-2026 Lyn and the Fiets contributors).

Changes since the copy are listed here.

- Renamed the crate from `fiets-ftms` to `ftms`, and set its manifest fields and lints
  here instead of inheriting them from Fiets' workspace.
- Added `ControlPointClient::send_in_control` and
  `FitnessMachineService::send_command_in_control`: they run a command only while the app
  holds control and never request it, so the app can't take the trainer back from another
  app without the rider asking.
