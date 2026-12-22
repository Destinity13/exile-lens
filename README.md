<p align="center">
  <img src="assets/banner.png" alt="Exile Lens: price check overlay for Path of Exile 2" width="100%">
</p>

<p align="center">
  <a href="https://github.com/Destinity13/exile-lens/releases/latest"><img src="https://img.shields.io/github/v/release/Destinity13/exile-lens?style=for-the-badge&color=b8945a&labelColor=1b1712&label=release" alt="Latest release"></a>
  <a href="https://github.com/Destinity13/exile-lens/releases"><img src="https://img.shields.io/github/downloads/Destinity13/exile-lens/total?style=for-the-badge&color=b8945a&labelColor=1b1712" alt="Downloads"></a>
  <a href="https://github.com/Destinity13/exile-lens/actions/workflows/build.yml"><img src="https://img.shields.io/github/actions/workflow/status/Destinity13/exile-lens/build.yml?branch=main&style=for-the-badge&labelColor=1b1712&label=build" alt="Build"></a>
  <img src="https://img.shields.io/badge/platform-Linux%20%7C%20Windows-6fd0b0?style=for-the-badge&labelColor=1b1712" alt="Linux and Windows">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/Destinity13/exile-lens?style=for-the-badge&color=62584a&labelColor=1b1712" alt="MIT license"></a>
  <a href="https://ko-fi.com/destinity13"><img src="https://img.shields.io/badge/Ko--fi-support%20the%20project-ff5e5b?style=for-the-badge&logo=kofi&logoColor=white&labelColor=1b1712" alt="Support on Ko-fi"></a>
</p>

<p align="center">
  <b>Hover an item. Press Alt+E. Know what it is worth, and whether it fits your build.</b><br>
  Prices from truly comparable offers, what the market says about every modifier, and build aware checks.<br>
  Native on Linux (KDE Plasma, Wayland) and Windows. One key, nothing else.
</p>

<p align="center">
  <a href="https://github.com/Destinity13/exile-lens/releases/latest"><b>⬇ Download</b></a>
  &nbsp;·&nbsp; <a href="#install">Install</a>
  &nbsp;·&nbsp; <a href="#is-this-allowed">Is this allowed?</a>
  &nbsp;·&nbsp; <a href="#features">Features</a>
  &nbsp;·&nbsp; <a href="https://ko-fi.com/destinity13">☕ Ko-fi</a>
</p>

> [!TIP]
> **New in 0.5.0:** prices from instant buyout offers (what you can really buy right now),
> weapons compared by DPS and armour by its defences, your own price check key set in the panel,
> Esc to close, typing in the search fields, and large controls for trackpads, Steam Controller
> and Steam Deck. Earlier versions update themselves.
> [All changes](CHANGELOG.md)

> [!NOTE]
> **Beta.** The Linux version is played with daily. The Windows version is new: it starts, draws
> and rates items on real Windows, but needs players to try it in game. Feedback is very welcome
> in the [issues](../../issues).

<br>

<table>
<tr>
<td width="50%" valign="top">
<img src="assets/shot-ring2.png" alt="Rare ring with live price and market insight per modifier">
<p align="center"><sub><b>Rares</b>: price from comparable offers, and under every modifier what the market says about it</sub></p>
</td>
<td width="50%" valign="top">
<img src="assets/shot-buildfit.png" alt="Build aware check">
<p align="center"><sub><b>Your build</b>: load a Path of Building code and every check shows what fits and what beats your gear</sub></p>
</td>
</tr>
<tr>
<td valign="top">
<img src="assets/shot-staff.png" alt="Staff with an uncertain price">
<p align="center"><sub><b>Honest prices</b>: when offers spread widely it says so, and opens the same comparable search on the trade site</sub></p>
</td>
<td valign="top">
<img src="assets/shot-build.png" alt="Build tab">
<p align="center"><sub><b>Build tab</b>: class, main skill and the target item for every slot</sub></p>
</td>
</tr>
<tr>
<td valign="top">
<img src="assets/shot-uniq.png" alt="Unique item with poe.ninja price">
<p align="center"><sub><b>Uniques</b>: poe.ninja price, 7 day trend and live offers</sub></p>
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
- **Comparable, not identical.** Exile Lens searches the trade site the way an experienced trader would: the modifiers that make the item valuable must be there, most of the others too, and every value must sit close to yours (15 % below to 25 % above). Resistances and attributes count as totals, the way buyers search for them.
- **Every offer is scored** by how close it is to your item. Far-off offers, bait prices and one seller flooding the list are left out, and you see which and why.
- **Market insight under every modifier**, without extra searches: what comparable offers typically have, where yours stands, and whether offers with it cost more.
- **Why pricier offers cost more**: modifiers that most of the more expensive comparable offers have and yours lacks.
- **Honest about uncertainty.** Few offers or a wide spread is shown in red, with a button straight to the same comparable search on the trade site.
- **Currency and uniques** get their poe.ninja price at once, with the 7 day trend.

### 🧬 Your build
- **Load any build**: copy the Path of Building code (Mobalytics, poe.ninja, Maxroll and most guides have a "Copy PoB" button, pobb.in and poe.ninja/pob links work too) and click Import in the Build tab.
- **Every check knows your build**: modifiers your build wants get a pink mark, and the panel says "Fits 3 of 5 stats your build wants" or "Upgrade for your build".
- **Compared with what you wear**: click "I wear this" on your own items once, and later checks show exactly what you gain and lose.
- **Uniques from your build** light up pink with their own sound.

### 🎲 Rolls
- **Tier and roll for every modifier**, from Weak to Excellent, with the full tier ladder.
- **Roll quality** from 0 to 100 for the whole item.
- **Room to craft**: open prefixes and suffixes and the best outcomes at this item level.

### ✨ Highlights and sounds
| Colour | Means | Sound |
| --- | --- | --- |
| 🩷 Pink | Fits your build or beats your gear | A rising four-note chime |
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
| One action per key press | The price check key sends the game's own copy shortcut **once**. Holding the key down still gives exactly one check. Nothing repeats, nothing is automated. |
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
4. Hover an item and press **Alt+E**. You can pick another key under **⚙**.

Windows SmartScreen may warn about an unknown publisher, because the file is not code signed.
Click *More info* and *Run anyway*. Quit Exile Lens from its tray icon.

### 🐧 Linux

```sh
tar xzf ExileLens-linux-x64.tar.gz
cd ExileLens && ./install.sh
```

The installer copies everything to `~/.local/share/exile-lens` and adds autostart. Start Exile
Lens from the menu. The price check key is **Alt+E** until you pick another one under **⚙**, and a
new key works at once.

On KDE Plasma the key is registered with the desktop's own shortcut service, only while Exile Lens
runs. On other desktops it is grabbed through X11, which also covers games running through
XWayland. If your desktop offers neither, bind any key to
`~/.local/share/exile-lens/exile-lens --price-check` in its shortcut settings.

Needs `webkit2gtk-4.1` and `gtk3`, and write access to `/dev/uinput` for your user (usually the
`input` group or a udev rule).

## Use

| | |
| --- | --- |
| Check an item | **Alt+E** while hovering it (the key is yours to choose under **⚙**) |
| Load your build | Copy a Path of Building code or pobb.in link, then **Build** tab, **Import build from clipboard** |
| Compare with your gear | Check an item you wear, click **I wear this** |
| Close the panel | **Esc**, the price check key over nothing, or **✕** |
| Type in a search field | Click it. Esc or Enter gives the keyboard back to the game |
| Scroll without a wheel | Drag the panel content, or turn on **Large controls** for scroll buttons |
| Move the panel | Hold **✥** and drag |
| Size, sound, live search, updates | **⚙** |
| Quit | Right-click the brass diamond in the tray, **Quit Exile Lens** |

<p align="center"><img src="assets/shot-settings.png" alt="Settings" width="420"></p>

### 🎮 Steam Controller and Steam Deck

Exile Lens is made to be used with a trackpad as the mouse.

1. In Steam Input, bind a back grip to the key combination of your price check key, for example
   Alt+E.
2. Turn on **Large controls** under **⚙**: bigger buttons, and a bar with two wide scroll buttons.
3. Point at an item with the trackpad and press the grip. Everything in the panel works with a
   click, nothing needs a keyboard. Dragging the content scrolls it.

<p align="center"><img src="assets/shot-large.png" alt="Large controls and the key choice" width="420"></p>

## Known limits

- Typing into the search and league fields does not work while the panel refuses keyboard focus
  (Windows, and Linux in XWayland mode). Clicking and sliders work.
- Offers are asking prices. Nobody outside GGG can see completed sales.

## Build from source

```sh
cargo build --release
```

Linux needs the development packages of GTK 3, WebKitGTK 4.1 and gtk-layer-shell. Windows needs the
MSVC toolchain and the WebView2 runtime, which Windows 10 and 11 already have.

## Roadmap

- Weighting stats by what your build actually scales (damage type, defence type) instead of by the build's items.
- Your feedback decides the rest: open an [issue](../../issues) with an idea.

See the [changelog](CHANGELOG.md) for what changed in each version.

## Support

Exile Lens is free and stays free, with no ads and no account. If it saves you some Divines and you
want to give something back, you can buy me a coffee on Ko-fi. Completely optional, and a star on
the repo or an issue with feedback helps just as much.

<p align="center"><a href="https://ko-fi.com/destinity13"><img src="https://storage.ko-fi.com/cdn/kofi3.png?v=6" alt="Buy me a coffee on Ko-fi" height="44"></a></p>

## License

MIT, see [LICENSE](LICENSE). Third-party material is listed in [THIRD-PARTY.md](THIRD-PARTY.md).

<p align="center"><sub>This product isn't affiliated with or endorsed by Grinding Gear Games in any way.</sub></p>
