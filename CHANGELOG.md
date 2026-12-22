# Changelog

## 0.5.1 (beta), 23 Dec 2026

- **Rare weapons and armour are compared across every base of their class**, the way buyers search: a bow against every bow with similar DPS, a body armour against every body armour with similar defences. Many more comparable offers, and prices for items whose own base is hardly ever listed. Rings, amulets, belts, staves, wands and sceptres stay with their base, because the implicit or the granted skill decides their price
- Damage and defences count at 20 % quality, as on the trade site, so an item without quality is no longer rated too low
- Items whose base is not in the trade list are searched by their class instead of showing no price
- Magic and normal items: the base is found even with affixes or "Superior" in the name
- README, banner and all screenshots renewed

## 0.5.0 (beta), 22 Dec 2026

- **Prices from instant buyout offers.** Live prices now come from offers that can be bought at once, the way the trade site itself searches by default. In-person offers, which are often bait or outdated, are only used when nothing else exists, and are marked
- **Weapons are compared by DPS, armour by its defences.** Physical, elemental or total DPS, armour, evasion and energy shield are read from the item and searched as such, instead of comparing the single modifiers behind them
- When there are many comparable offers, the search asks for every stat that matters on your item. When nothing close exists, it shows offers that are at least as good and says so
- **Your own price check key**, picked in the panel under ⚙. A new key works at once. On KDE Plasma no logging out is needed any more, and the key only exists while Exile Lens runs
- Holding the key down gives exactly one check, on every system
- **Esc closes the panel.** The game still gets the key
- **Typing in search fields**: click a field and type, Esc or Enter gives the keyboard back to the game
- **Large controls** for trackpads, Steam Controller and Steam Deck: bigger buttons, scroll buttons, and dragging the content scrolls it. No dropdowns anywhere, every choice is one click
- League choice as a list of the current leagues
- New status list under ⚙ that shows what works and what does not (key, copying from the game, market prices, live offers, game log), with a button that copies diagnostics without names or paths
- A warning with a retry button when market prices could not be loaded
- A pause ordered by the trade site is remembered across restarts, and the own limits are stricter
- Linux installer no longer writes a KDE shortcut entry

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

