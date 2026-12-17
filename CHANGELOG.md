# Changelog

## 0.4.2 (beta), 17 Dec 2026

- Quit means quit: after "Quit Exile Lens" the Alt+E shortcut no longer starts it again on Linux. Start it from the menu (or log in again) to use it
- The first Alt+E right after a start no longer fails with "Virtual keyboard not ready"

## 0.4.1 (beta), 17 Dec 2026

- Build import works with codes copied from Mobalytics and other sites on Linux (Wayland): when the browser and the game hand the clipboard over differently, Exile Lens now tries every way to read it instead of taking an old item text
- Build codes are found even with text, quotes, line breaks or invisible characters around them

## 0.4.0 (beta), 17 Dec 2026

- **Much more accurate prices.** Comparable search instead of identical: key modifiers required, most side modifiers, values in a window around yours. Every offer is scored by how close it is; far-off offers no longer count. Example: a +3 cold staff went from "36 ex" to the real 1 to 5 ex.
- Resistances and attributes are compared as totals, like buyers search
- Market insight under every modifier and "why pricier offers cost more", without extra searches
- Real cheap offers are no longer thrown out as bait when there are few offers
- **Build aware checks**: import a Path of Building code, see what fits your build and what beats your gear, new Build tab, pink highlight and sound
- "I wear this" to compare against your own items
- Start screen, tray icon on Linux, start message on Linux and Windows
- Windows: desktop notifications for price alerts and trade whispers
- The trade site button opens the same comparable search

## 0.3.0 (beta), 17 Dec 2026

First public release.

- Windows version (beta): frameless always-on-top panel that never takes focus from the game, Alt+E, tray icon
- Price always at the top, live trade offers for rares, magic items and uniques
- At most two trade searches per item, the same item again within 5 minutes costs none
- Value per modifier, now also for uniques
- Uncertain prices marked in red with a button to the trade site
- Short quiet sounds for valuable items, top rolls, crafting bases and deadly waystones, adjustable
- Auto updater with SHA-256 check, can be turned off
- Panel can be moved by dragging and resized from 70 to 220 percent
- Typeface Alegreya (open license) built in, Fontin is used when installed

