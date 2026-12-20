# Phase 10b: Indoor Ride as a Mac app: check on the Mac

`tools/package-mac.sh` builds `Indoor Ride.app`: the same release build, with the app
icon in Finder and the Dock, and its own Bluetooth permission (macOS asks for the app
itself, with the text "Indoor Ride uses Bluetooth to control your smart trainer…",
instead of for Terminal). It's signed with your `Indoor Ride Developer` certificate and
the same identifier as `tools/run-mac.sh`, so the keychain should keep its "Always
Allow".

About 10 minutes, no ride needed.

```bash
git pull
```

```bash
tools/package-mac.sh --install
```

It ends with `Built target/release/Indoor Ride.app (0.3.0)` and
`Installed /Applications/Indoor Ride.app`. If it says it signed ad hoc, the
certificate wasn't found: say so.

## 1. It starts from Applications

1. Quit any Indoor Ride started from the terminal.
2. Open **Applications** in Finder: **Indoor Ride** has the app icon. Double-click it.
3. It opens on Home with your data folder, as before. The Dock shows the icon and the
   name **Indoor Ride**, and the menu bar says **Indoor Ride**.

## 2. The keychain

1. Open **Uploads** (or Settings with AI on), where the app reads the keychain.
2. Note whether macOS asks for the keychain. If it does, enter your login password and
   click **Always Allow**; quit and reopen the app: it shouldn't ask again.

## 3. Bluetooth

1. Open **Sensors** and scan.
2. macOS asks whether **Indoor Ride** may use Bluetooth, with the text above. Click
   **Allow**. (If it doesn't ask, check System Settings → Privacy & Security →
   Bluetooth: Indoor Ride should be listed and on.)
3. The KICKR is found and connects as before.

## 4. Updating

1. Run `tools/package-mac.sh --install` again.
2. Open the app: it doesn't ask for Bluetooth or the keychain again.

Note anything that differs, with the text macOS or the app shows.

## Result (2026-12-20)

Steps 1 to 3 passed on the Mac: the app installs and opens from Applications, and the
keychain and Bluetooth each asked once, with no repeat prompts. Step 4 (rebuilding over
the installed app) is still to check.
