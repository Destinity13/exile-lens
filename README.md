# Exile Lens

A price check overlay for Path of Exile 2 on Linux and Windows.

Hover an item, press **Alt+E**, and a panel next to your inventory shows what it is worth and
how good its rolls are.

> This product isn't affiliated with or endorsed by Grinding Gear Games in any way.

**Status: beta.** The Linux version is used daily on KDE Plasma (Wayland). The Windows version
is new and needs testers.

## What it does

- **Price first.** Currency and uniques get their poe.ninja price at once. Rares, magic items
  and uniques also get the current offers from the official trade site.
- **Roll quality.** Every modifier shows its tier, where your roll sits in its range, and a
  verdict from Weak to Excellent.
- **Value per modifier.** One click shows how much each modifier adds to the price.
- **Honest about uncertainty.** If there are too few comparable offers, the price is marked as
  a rough guess and a button opens the same search on the trade site.
- **Highlights and sounds.** Valuable items, top rolls, good crafting bases and deadly
  waystones get their own colour and a short, quiet sound. Volume is adjustable.
- **Market tab.** Prices and 7 day trends for currency and uniques, a watchlist and price
  alerts.
- **Character and guide tabs.** Session stats, trade whispers and a campaign helper, all taken
  from the game's own log file.
- **Updates itself** from the releases of this repository. You can turn that off.

## Is this allowed?

Exile Lens is built around Grinding Gear Games' rules for third-party tools:

- One press of Alt+E does exactly one thing in the game: it sends the game's own copy shortcut
  (Ctrl+Alt+C) once. Nothing is automated, nothing repeats.
- It never reads or changes game memory or game files. The only game file it opens is the log
  file `Client.txt`, read-only.
- It reads the clipboard once per key press.
- Live prices use the same trade site search that other price check tools use. That search is
  tolerated by GGG but not an officially documented interface. Exile Lens keeps well below the
  site's rate limits, never retries a rejected request, and you can switch live search off in
  the settings. With it off, only poe.ninja and a link to the trade site are used.

No tool can promise what GGG decides in the future. Use it at your own judgement.

## Install

### Windows (beta)

1. Download `exile-lens-windows-x64.exe` from the [latest release](../../releases/latest).
2. Put it in a folder of its own and start it. A small diamond appears in the tray and the
   panel shows once.
3. In the game, use **Windowed Fullscreen**. Overlays cannot draw over exclusive fullscreen.
4. Hover an item and press Alt+E.

Windows may warn about an unknown publisher because the file is not code signed. Quit through
the tray icon.

### Linux

1. Download `ExileLens-linux-x64.tar.gz` from the [latest release](../../releases/latest) and
   unpack it.
2. Run `./install.sh`. It copies the program to `~/.local/share/exile-lens`, adds it to
   autostart and, on KDE Plasma, binds Alt+E. Log out and in once so the shortcut is active.
3. On other desktops, bind a key to `~/.local/share/exile-lens/exile-lens --price-check`
   yourself.

Needs `webkit2gtk-4.1` and `gtk3`, and write access to `/dev/uinput` for your user (on most
distributions: be in the `input` group or have a matching udev rule).

## Use

| Action | How |
| --- | --- |
| Check an item | Alt+E while hovering it |
| Close the panel | Alt+E with nothing under the cursor, or the ✕ |
| Move the panel | Hold ✥ and drag |
| Size, sound, live search, updates | ⚙ |

## Build from source

```
cargo build --release
```

Linux needs the development packages of GTK 3, WebKitGTK 4.1 and gtk-layer-shell. Windows needs
the MSVC toolchain and the WebView2 runtime, which Windows 10 and 11 normally have.

## Known limits of the beta

- Typing into the search and league fields does not work while the panel refuses keyboard
  focus (Windows, and Linux in XWayland mode). Clicking and sliders work.
- Windows has no desktop notifications for trade whispers and price alerts yet.
- Prices of offers are asking prices. Nobody outside GGG can see completed sales.

## License

MIT, see [LICENSE](LICENSE). Third-party material is listed in [THIRD-PARTY.md](THIRD-PARTY.md).
