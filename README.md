# TF2 Inventory Manager

A standalone Windows desktop app for rearranging a Team Fortress 2 backpack. It talks to the
Steam Game Coordinator through the local Steam client — **no DLL injection, no TF2 process, no
credentials, no game server**.

Built with Rust + egui. The backpack is drawn to look and behave like the in-game one: 10×5 slots
per page, TF2 Build typeface, quality-tinted slots, drag an item between slots or across pages.

[![Download for Windows](https://img.shields.io/badge/Download-latest_for_Windows-2f6f3e?style=for-the-badge&logo=windows&logoColor=white)](https://github.com/Repurify/tf2-inventory-manager/releases/latest)

## Install (no coding needed)

1. Click the **Download** button above — it opens the Releases page.
2. Download the newest **`TF2-Inventory-Manager-v*-win64.zip`**. That is the app. Ignore
   `Source code (zip)` / `Source code (tar.gz)` — those are for developers.
3. Right-click the downloaded zip → **Extract All** → extract it anywhere you like
   (Desktop is fine). Do not run the exe from inside the zip.
4. Start **Steam** and log in. **Close Team Fortress 2** if it is running.
5. Open the extracted folder and double-click **`TF2 Sorter.exe`**.
6. Windows may show "Windows protected your PC" because the app is unsigned. Click
   **More info → Run anyway**.
7. The first launch downloads the item list from the internet once (a few seconds) and
   saves it in a `cache` folder next to the exe. After that it works offline.

You should see your own backpack. Nothing is changed until you press **Apply**, and every
Apply makes a backup first.

### Which file do I want?

| File on the Releases page | Who it is for |
|---|---|
| `TF2-Inventory-Manager-v*-win64.zip` | **Everyone.** The app, ready to run. |
| `Source code (zip)` / `Source code (tar.gz)` | Developers who want to build it themselves. |

### If something looks wrong

| Symptom | Fix |
|---|---|
| "steam_api64.dll not found" / no item icons | The app searches every drive for TF2. If yours is somewhere unusual, set `STEAM_API_DLL` to the full path of `...\Team Fortress 2\bin\x64\steam_api64.dll` |
| Nothing loads, no items | Steam must be running and logged in, and TF2 must be closed |
| "Windows protected your PC" | More info → Run anyway (the exe is not code-signed) |
| Icons stay empty on first run | Give it a moment, the first launch decodes them from your game's VPKs |


## What it does

- **Two inventories.** `CURRENT` is what Steam reports; `PLANNED` is your draft. Nothing is sent to
  the GC until you press **Apply**, and Apply asks first.
- **Drag and drop.** Click to pick up, click again to place; or hold and drag. Hovering a page
  number mid-drag flips the page after 0.5 s (`tf_backpack_page_button_delay`), and dropping straight
  onto a page number sends the selection there.
- **Selection.** Click, Ctrl-click to toggle, Shift-click for a range. `Select all (n)` /
  `Select matching (n)` selects whatever the filters currently match, and the button says which.
- **Filters.** Name, quality, kind, class, craftable / tradable / holiday. The quality list is built
  from the qualities actually in your bag, so Collector's or Decorated only appear if you own one.
- **Sorting.** Class → slot → name, or by name / quality / level / defindex / slot, ascending or
  descending, applied to the whole bag or just the selection.
- **Dedupe uniques.** One copy of every distinct Unique weapon is collected at the end in class →
  slot order; craftable+tradeable duplicates are packed at the front so they can be turned into
  metal; ineligible duplicates sit just behind them.
- **Rarity borders.** The game's own palette, read from `resource/clientscheme.res` — Unique gold,
  Haunted teal, Decorated white, Collector's red, and so on. Filtered-out slots dim completely,
  border included.
- **Backups.** Every apply writes `backups/layout-<unix>.txt` first; `undo` puts it back.
- **Scale.** 4,000 items / 80 pages (the current cap), with the bag growing as the window does.

## Safety

- Positions are the only thing ever written. No craft, delete, trade, open, consume, equip or rename.
- The GC does not swap: moving onto an occupied slot creates a *duplicate position*. The planner
  routes every move through free slots and rejects colliding plans.
- A sent packet is not a success — the result is verified against a fresh cache refresh, and a
  missing echo is not treated as a failure.

## Requirements

- Windows x64
- Steam running and logged in, **TF2 closed**
- Rust toolchain to build (`cargo`), or use the prebuilt exe

## Build

```
cd app
cargo build --release
```

The binary is `app/target/release/tf2-sorter.exe`.

## Run

```
tf2-sorter                 # live: your real backpack, read-only until you Apply
tf2-sorter demo            # offline: 4,000-item synthetic bag, 80 pages, every quality
tf2-sorter status          # CLI: steamid, items, slots, pages, position conflicts
tf2-sorter backup          # write a backup without changing anything
tf2-sorter undo <file> --apply
```

`demo` needs no Steam, no TF2 and no GC session — it exists so the UI can be worked on offline.

## Configuration

| Variable | Meaning |
|---|---|
| `STEAM_API_DLL` | Path to `steam_api64.dll` if the game is not in a standard Steam library |
| `TF_LOCALE_TXT` | Explicit localisation file for item names (defaults to the install's `tf_english.txt`) |

Item definitions (`items_game.txt`), localisation and backpack textures are read from **your own**
game installation. Nothing is bundled except the UI typeface.

Item names are read from `tf_english.txt` even on a non-English install — English ships with every
copy of the game, the schema's canonical names come from it, and TF2 Build only covers Latin glyphs.
If that file is somehow missing, the first `tf_<language>.txt` present is used instead of falling
back to raw `#TF_...` tokens.

## Layout

```
app/src/
  main.rs        CLI + demo fixture
  ui.rs          the egui app: backpack grid, pager, filters, toolbar
  editor.rs      planned layout, selection, sorting, dedupe
  planner.rs     move planning through free slots (property-tested)
  pipeline.rs    schema -> items -> plan
  schema.rs      items_game prefab resolution
  vdf.rs         KeyValues parser
  inventory.rs   inventory model
  session.rs     Steam session + GC connection
  gc.rs          ISteamGameCoordinator FFI (no injection)
  proto.rs       GC message structs
  icons.rs       VPK texture lookup + icon cache
  vpk.rs / vtf.rs  VPK index and VTF decoding
  backup.rs      layout backups and undo
  community.rs   optional name/enrichment cache
assets/          TF2 Build typeface (see note below)
```

## Note on assets

`assets/tf2build-fixed.ttf` is Valve's TF2 Build typeface, extracted from the game for UI fidelity. It is
Valve's property, is **not** covered by any licence offered by this project, and is included only so
the UI looks right out of the box. Delete `assets/` and the app falls back to egui's default font.

`fix_font.py` documents the glyph repair applied to the shipped font (`tf2build-fixed.ttf`): every
glyph re-emitted through skia-pathops, no stale hinting.

## Building

```
cd app && cargo build --release
cp target/release/tf2-sorter.exe "../TF2 Sorter.exe"
python3 tools/stamp_icon.py "../TF2 Sorter.exe"
```

The last step is not optional for a release: egui sets the window icon at runtime, but Explorer
reads the PE resource, and there is no `rc.exe`/`windres` here. `tools/stamp_icon.py` writes the
icon group into the exe with the Win32 resource API.
