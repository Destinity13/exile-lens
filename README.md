<p align="center">
  <img src="assets/banner.png" alt="Exile Lens: price check overlay for Path of Exile 2" width="100%">
</p>

<p align="center">
  <a href="https://github.com/Destinity13/exile-lens/releases/latest"><img src="https://img.shields.io/github/v/release/Destinity13/exile-lens?style=for-the-badge&color=b8945a&labelColor=1b1712&label=release" alt="Latest release"></a>
  <a href="https://github.com/Destinity13/exile-lens/releases"><img src="https://img.shields.io/github/downloads/Destinity13/exile-lens/total?style=for-the-badge&color=b8945a&labelColor=1b1712" alt="Downloads"></a>
  <a href="https://github.com/Destinity13/exile-lens/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/Destinity13/exile-lens/build.yml?branch=main&style=for-the-badge&labelColor=1b1712&label=build" alt="Build"></a>
  <img src="https://img.shields.io/badge/platform-Linux%20%7C%20Windows-6fd0b0?style=for-the-badge&labelColor=1b1712" alt="Linux and Windows">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/Destinity13/exile-lens?style=for-the-badge&color=62584a&labelColor=1b1712" alt="MIT license"></a>
</p>

<p align="center">
  <b>Hover an item. Press Alt+E. Know what it is worth.</b><br>
  Real market prices, tier and roll ratings for every modifier, and what each modifier adds to the price.<br>
  Native on Linux (KDE Plasma, Wayland) and Windows. One key, nothing else.
</p>

<p align="center">
  <a href="https://github.com/Destinity13/exile-lens/releases/latest"><b>⬇ Download</b></a>
  &nbsp;·&nbsp; <a href="#install">Install</a>
  &nbsp;·&nbsp; <a href="#is-this-allowed">Is this allowed?</a>
  &nbsp;·&nbsp; <a href="#features">Features</a>
</p>

> [!NOTE]
> **Beta.** The Linux version is played with daily. The Windows version is new: it starts, draws
> and rates items on real Windows, but needs players to try it in game. Feedback is very welcome
> in the [issues](../../issues).

<br>

<table>
<tr>
<td width="50%" valign="top">
<img src="assets/shot-uniq.png" alt="Unique item with poe.ninja price">
<p align="center"><sub><b>Uniques</b>: poe.ninja price, 7 day trend, live offers and your own price history</sub></p>
</td>
<td width="50%" valign="top">
<img src="assets/shot-rare.png" alt="Rare item with tiers and roll ratings">
<p align="center"><sub><b>Rares</b>: live market price, tier and roll of every modifier, room to craft</sub></p>
</td>
</tr>
<tr>
<td valign="top">
<img src="assets/shot-way.png" alt="Waystone danger rating">
<p align="center"><sub><b>Waystones</b>: danger rating with the modifiers that can end your run</sub></p>
</td>
<td valign="top">
<img src="assets/shot-market.png" alt="Market tab">
<p align="center"><sub><b>Market</b>: currency and unique prices, trends, watchlist and price alerts</sub></p>
</td>
</tr>
</table>

## Features

### 💰 Price
- **Price first, always.** The price sits at the top. Everything else comes below it.
- **Currency and uniques** get their poe.ninja price at once, with the 7 day trend.
- **Rares, magic items and uniques** also get the current offers from the official trade site:
  a fair price, a quick sale price and a patient price.
- **Smart filtering.** Bait prices, one seller flooding the list and stale cheap offers are left
  out of the estimate, and you can see which ones and why.
- **Honest about uncertainty.** With too few comparable offers the price is shown in red as a
  rough guess, with a button straight to the same search on the trade site.
- **Value per modifier.** One click shows how much each modifier adds. On uniques it shows what
  your roll is worth compared with any roll.

### 🎲 Rolls
- **Tier and roll for every modifier**, from Weak to Excellent, with the full tier ladder.
- **Roll quality** from 0 to 100 for the whole item.
- **Room to craft**: open prefixes and suffixes and the best outcomes at this item level.

### ✨ Highlights and sounds
| Colour | Means | Sound |
| --- | --- | --- |
| 🟡 Gold | Worth a Divine or more | A bright chime, a fanfare from 50 Divine |
| 🟣 Violet | Top tier rolls | A clear double tone |
| 🟢 Green | Great crafting base | A soft tone |
| 🔵 Blue | Rarely listed unique | A single high note |
| 🔴 Red | Deadly waystone or uncertain price | A low warning |

Sounds are short and quiet. One slider sets the volume, 0 turns them off.

### 🧭 More
- **Market tab** with search, categories, watchlist and price alerts.
- **Character tab** with level, deaths, maps per hour and trade whispers, read from the game log.
- **Campaign guide** that follows you zone by zone.
- **Pin and compare** two items side by side.
- **Recent checks** to reopen anything you looked at.
- **Move it anywhere**: hold ✥ and drag. **Any size**: from 70 % to 220 %.
- **Updates itself** from this repository, checked against a SHA-256 checksum. Can be turned off.

## Is this allowed?

Exile Lens is built around Grinding Gear Games' rules for third-party tools.

| Rule | What Exile Lens does |
| --- | --- |
| One action per key press | Alt+E sends the game's own copy shortcut **once**. Nothing repeats, nothing is automated. |
| Do not touch the game | It never reads or changes game memory or game files. |
| Logs only with the player's knowledge | The only game file it opens is `Client.txt`, **read only**. |
| Clipboard | Read **once** per key press. |
| Trade site | Uses the same search as other price tools, stays well below its rate limits, never retries a rejected request, and caches results so the same item costs no second search. Live search can be turned off. |

The trade site search is tolerated by GGG but not an officially documented interface. No tool can
promise what GGG decides in the future, so use it at your own judgement.

## Install

### 🪟 Windows

1. Download **`exile-lens-windows-x64.exe`** from the [latest release](../../releases/latest).
2. Put it in a folder of its own and start it. A brass diamond appears in the tray and the panel
   shows once.
3. In Path of Exile 2 use **Windowed Fullscreen**. No overlay can draw over exclusive fullscreen.
4. Hover an item and press **Alt+E**.

Windows SmartScreen may warn about an unknown publisher, because the file is not code signed.
Click *More info* and *Run anyway*. Quit Exile Lens from its tray icon.

### 🐧 Linux

```sh
tar xzf ExileLens-linux-x64.tar.gz
cd ExileLens && ./install.sh
```

The installer copies everything to `~/.local/share/exile-lens`, adds autostart and, on KDE Plasma,
binds **Alt+E**. Log out and in once. On other desktops bind any key to
`~/.local/share/exile-lens/exile-lens --price-check`.

Needs `webkit2gtk-4.1` and `gtk3`, and write access to `/dev/uinput` for your user (usually the
`input` group or a udev rule).

## Use

| | |
| --- | --- |
| Check an item | **Alt+E** while hovering it |
| Close the panel | **Alt+E** over nothing, or **✕** |
| Move the panel | Hold **✥** and drag |
| Size, sound, live search, updates | **⚙** |

<p align="center"><img src="assets/shot-settings.png" alt="Settings" width="420"></p>

## Known limits

- Typing into the search and league fields does not work while the panel refuses keyboard focus
  (Windows, and Linux in XWayland mode). Clicking and sliders work.
- Windows has no desktop notifications for trade whispers and price alerts yet.
- Offers are asking prices. Nobody outside GGG can see completed sales.

## Build from source

```sh
cargo build --release
```

Linux needs the development packages of GTK 3, WebKitGTK 4.1 and gtk-layer-shell. Windows needs the
MSVC toolchain and the WebView2 runtime, which Windows 10 and 11 already have.

## Roadmap

- **Build aware checks.** Paste a Path of Building code (Mobalytics, poe.ninja and most build sites offer one) and Exile Lens tells you which rolls matter for your build, marks items that fit and says when an item beats what you wear.
- Desktop notifications on Windows.

See the [changelog](CHANGELOG.md) for what changed in each version.

## License

MIT, see [LICENSE](LICENSE). Third-party material is listed in [THIRD-PARTY.md](THIRD-PARTY.md).

<p align="center"><sub>This product isn't affiliated with or endorsed by Grinding Gear Games in any way.</sub></p>
