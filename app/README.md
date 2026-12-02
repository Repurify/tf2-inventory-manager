# tf2-sorter (Rust)

Standalone TF2 backpack sorter. Borrows the running Steam client's GC session through
`steam_api64.dll` — no password, no Steam Guard, no second login, no TF2 process.

Requires: Steam running and logged in, TF2 **closed** (appid 440 must be free).

```
cargo build --release
target/release/tf2-sorter status
```

## Commands

| Command | What it does |
|---|---|
| `status` | steamid, item count, slots, pages, position conflicts, unplaced items |
| `dump [page]` | render one page as a 5×10 grid |
| `move <itemId> <pos>` | move one item, verify against a fresh cache |
| `swap <idA> <idB>` | plan + apply a collision-free swap, verify |
| `plan-demo` | plan a 10-item reversal and prove it by simulation (no writes) |
| `classify [n]` | schema + localisation report for the first n items |
| `sort` | full dry run: categories, page layout, move count, page-1 preview |
| `sort --show` | dry run + the contents of the Unsorted bucket |
| `sort --apply` | apply it: pre-sort backup, batches of 50, refresh + verify every item |
| `gcsort <type>` | `k_EMsgGCSortItems` — the server-side sort bots use |
| `def <defindex>` | dump one definition with its resolved prefab chain |
| `backup` | write `backups/layout-<unix>.txt` (item IDs + positions) |
| `undo [file] [--apply]` | restore the newest (or named) backup |
| `icon <defindex>` | decode one backpack icon from the game's VPKs to `cache/icon_<def>.png` |
| `gui` (or no args) | launch the TF2-styled backpack window |

The window shows the real backpack: TF2 panel colour (`#2E2B2A`), rarity borders and
quality colours taken from the game's own `clientscheme.res`, and item icons decoded
straight out of `tf2_textures_*.vpk` (VTF/DXT5, cached in `cache/icons/`).

Environment: `STEAM_API_DLL` overrides the DLL path.

## Modules

```
gc.rs         steam_api64.dll / steamclient64.dll → ISteamGameCoordinator001
proto.rs      typed prost mirrors of the GC messages we use
session.rs    welcome → SO cache → moves → refresh verification
inventory.rs  CSOEconItem parsing, position token maths, integrity checks
schema.rs     items_game.txt + prefab resolution + localisation tokens
vdf.rs        KeyValues parser (Valve ships tf_english.txt as UTF-16LE)
rules.rs      classification conditions, categories, limits
layout.rs     page pins, keep-together, separators
planner.rs    collision-free permutation planner
backup.rs     save / restore layout
community.rs  fallback names for defindexes missing from the schema
vpk.rs        VPK v2 reader (game archives)
vtf.rs        VTF decoder (DXT1/DXT5/BGRA/BGR/RGBA)
icons.rs      icon decode + disk cache + worker thread
pipeline.rs   load → classify → layout → plan, shared by CLI and GUI
ui.rs         egui window styled from the game's own resource files
```

## Invariants (learned the hard way — see ../PHASE2-RESULTS.md)

1. Positions are **1-based**; `0` means unplaced.
2. The GC **never swaps or shifts**. A move into an occupied slot leaves both items
   claiming it. The planner must route through free slots and refuse collisions.
3. A **missing echo is not a failure**. Verify with a full `CacheSubscribed` refresh,
   never by waiting for an update.
4. Prefabs live in the top-level `"prefabs"` block, not under `"items"`.
5. `static_attrs` are per-definition; per-item attributes only cover what varies per instance.
6. Every apply writes a backup first; `undo` restores by item ID, skipping items that are gone.

## Known gaps

- egui UI: not written.
- 50 defindexes have no `items_game.txt` entry; `community.rs` can name them but
  `steamcommunity.com` 429s anonymous requests from this IP. Needs the logged-in
  `steamLoginSecure` cookie path instead.
- `reskin` is not modelled (no schema flag exists, and neither `tf2-schema` nor
  `tf2-item-format` implements one). Rules should use `Defindex` overrides.
