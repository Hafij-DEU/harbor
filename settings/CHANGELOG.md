# Reefora Settings changelog

Newest first. The app shows the first 4 releases in What's new
(`src/whats_new.rs` reads this file when the app is built).

## v0.6.0 — 2026-12-28

- New: Software updates holds every update in one place: Security, Ubuntu, Apps and Firmware. Check for updates looks for all of them.
- New: Each group has its own Update button, and Install updates installs security, Ubuntu and app updates together. Firmware stays separate, because the PC must not lose power while it installs.
- Removed: The Windows 10 interface. Settings has one design now, Windows 11. If you used Windows 10, the app opens in Windows 11 and keeps all your settings.
- Improved: The window background has about half the colour tint it had with Lumina Glass and Glow, in light and dark mode.
- Improved: The title bar and Personalisation are simpler, without the Win 10 and Win 11 switch.

## v0.5.74 — 2026-12-27

- New: A pop-up tells you when a new version is out and installs it when you press Update. You can skip a version, or turn the daily check off in Privacy.
- Improved: Glass effects shows, for each app, only the options that app can paint. Reefora PDF is in the list now.
- Improved: With Lumina Glass, every card is as see-through as the storage bar on Home. The white layer over the other cards is gone.
- Improved: The package and the command are called reefora-settings now, like the app. It replaces win11-settings and keeps all your settings. Update Fusion Desk to version 73 too, or its blur behind this window stops.
- Improved: Settings is native now. Displays, extensions, Privacy & security, Advanced settings, the installed apps list and Free Up Space no longer need Python. Only Face Unlock still uses it.
- Improved: App lists show the sharpest icon a Flatpak app has.
- Fixed: Free Up Space no longer takes app data for left behind when the Flatpak or Snap list cannot be read.

## v0.5.73 — 2026-12-27

- New: Only one Settings window opens at a time. Opening it again, in the Windows 10 or Windows 11 interface, uses the window that is already open.
- Improved: Windows 10 and Windows 11 stay in step: switching keeps the page you are on and your search.
- Removed: Shadows and shading. The window, cards, menus and the Windows 10 header are flat now.

## v0.5.72 — 2026-12-24

- New: The app counts how many devices use it: once a day it sends its version, the system and a code that changes every month, no name and no files. Turn it off with Count this device in Privacy.

## v0.5.71 — 2026-12-24

- Improved: The icon you know is back, with a small coral added.

## v0.5.70 — 2026-12-24

- New: Harbor Settings is now called Reefora Settings and has a new icon. Your settings stay as they are.

## v0.5.69 — 2026-12-23
- New: Blush has its own switch in Personalisation, Glass effects. It makes the taskbar, menus and panels see-through and frosted with any glass style and any colours, such as Lumina with System accent. Needs Fusion Desk 70.
- New: See-through slider for Blush.
- New: What's new opens once after an update. Open it again from System, About.
- Removed: The Blush Glass preset. The Blush switch replaces it and keeps your style and colours.

## v0.5.68 — 2026-12-15
- New: One-time "Unlock keyring with Face Unlock" setup under Accounts, Face Unlock, so the keyring opens after a Face Unlock login.

## v0.5.67 — 2026-12-15
- New: Extensions has its own tile on the Windows 10 home screen, with quick links to Mobile Hotspot and Face Unlock.
- Improved: Search covers more settings and still finds them when you make a typo.

## v0.5.66 — 2026-12-15
- Improved: Fusion Desk options moved to Fusion Desk Companion. Open it from Extensions, Fusion Desk.
