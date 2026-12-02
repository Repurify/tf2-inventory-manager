# Where TF2 item data actually comes from

## 1. The game's own schema file — authoritative per-definition data

`items_game.txt` is the file the game itself loads. It is the only complete source for
per-definition data: `item_class`, `item_slot`, `used_by_classes`, `craft_class`,
`capabilities`, `static_attrs`, `tool` blocks, `holiday_restriction`, loot lists, paintkits.

- The GC hands us the exact current URL in `CMsgUpdateItemSchema.items_game_url`
  (`http://media.steampowered.com/apps/440/scripts/items/items_game.…txt`).
- Mirror / history: `SteamDatabase/GameTracking-TF2` → `tf/scripts/items/items_game.txt`.
- Parsed + localised dumps: `tsuza/tf2-item-schema` (VDF/JSON/XML, every language, auto-updated).

**Two traps, both hit in this project:**

1. **Prefabs live in their own top-level `"prefabs"` block.** `"items"` only holds defs.
   Resolve prefabs against *both* maps or every `"prefab" "weapon_scattergun"` silently
   resolves to nothing and the item looks empty.
2. **`static_attrs` are per-definition, not per-item.** `"set supply crate series" "118"`
   on a war paint case is a *static* attr in the def — it never appears in the econ item's
   attribute list, so `attribute 187` is not a crate test. Read `static_attrs` from the def.

Localisation: `tf/resource/tf_english.txt` is **UTF-16LE with a BOM**, `lang { Tokens { … } }`.
Item `item_name` values are tokens (`#TF_Weapon_Scattergun`) — resolve them or ship raw keys.

## 2. Steam Web API — same data, already flattened

`IEconItems_440` (API key required, `https://api.steampowered.com/IEconItems_440/…`):

| Endpoint | Gives |
|---|---|
| `GetSchemaItems/v1` | Every def **with prefabs already resolved**: `item_class`, `capabilities`, `attributes[]`, `used_by_classes`, `item_slot`, `tool`. Paginated, ≤1000 per call. |
| `GetSchemaOverview/v1` | `qualities`, `originNames`, `attributes` table, `item_sets`, particle effects, kill-eater score types, `items_game_url` |
| `GetPlayerItems/v1?steamid=` | The backpack with `defindex`, `quality`, `inventory` token, `attributes[]` (defindex + float value), `equipped` |
| `GetSchemaURL/v1` | Just the current `items_game_url` |

If an API key is available, `GetSchemaItems` is the cheapest way to get *correct*
flat data — it is what `tf2-schema` (TF2Autobot) builds its lookup tables from.
Without a key, `items_game.txt` + our own prefab resolver (what `app/src/schema.rs` does)
produces the same thing, and avoids shipping a key.

## 3. Reference implementations to copy behaviour from

| Project | Language | What to take |
|---|---|---|
| `danocmx/tf2-schema` | Node | The industry-standard flattening + name rules; used by every bot |
| `TF2Autobot/tf2-utils`, `tf2-backpack`, `tf2-item-format` | Node | SKU handling, name parsing edge cases, quality/killstreak rules |
| `lemon4ksan/g-man-tf2` | Go | Documented attribute constants: `2025` killstreak tier, `2014` sheen, `2013` killstreaker, `2027` australium, `187` crate series, `1031` paint |
| `Jengerer/jim` | C++ | GC protocol framing (see PHASE1-RESEARCH.md) |

## 4. Per-item data (not in the schema)

The econ item (`CSOEconItem`) is the only source for what a *specific* item is:

- `inventory` — position token (bit 30 = new, low 16 bits = slot+1)
- `quality`, `origin`, `flags`, `level`, `custom_name`
- `attribute[]` — `def_index` + 4-byte value (paint, killstreak tier, crate series as
  *applied at drop time*, spells, strange counters, unusual effect)
- `equipped_state` — class/slot

Anything static per defindex belongs in the schema; anything that varies per instance
belongs on the item. Mixing those two up is the source of most classification bugs.

## 5. When the schema has nothing at all

Some defindexes in a real backpack do not exist in the current `items_game.txt` — removed
items, paint cans, event leftovers. `def 45` resolves to literally nothing: no `item_name`,
no `item_class`, no prefab. The schema cannot name them, by definition.

For those, use the **public community inventory**, which the item server renders:

```
https://steamcommunity.com/inventory/<steamid64>/440/2?l=english&count=5000
```

It returns `assets[]` (`assetid` = the item ID we already have) and `descriptions[]`
(`name`, `type`, `market_hash_name`, `icon_url`, `tradable`, `marketable`). Joining on
`assetid` gives a display name and type for every item, including defs the local schema
doesn't know. No API key needed while the inventory is public.

That is the remaining gap in the current classifier: 50 of 475 items (22 distinct
defindexes) land in "Unsorted" purely because `items_game.txt` has no entry for them.

## 6. What this project uses

- Schema: `items_game.txt` from the GC URL, cached at `app/cache/items_game.txt`,
  parsed by `app/src/vdf.rs`, prefab-resolved by `app/src/schema.rs`.
- Localisation: `tf_english.txt` from the local TF2 install (optional).
- Per-item: the GC's SO cache (`CSOEconItem`), parsed in `app/src/inventory.rs`.
- Attributes: resolved by **name** from the schema's `attributes` table at runtime
  (`schema.attr("cannot trade")`), plus the documented constants above — never guessed.

## War paint names (`assets/paintkits.json`)

`paintkit_proto_def_index` -> war paint name. This mapping is **not in the game files**:
verified against this install *and* SteamTracking/GameTracking-TF2 that `items_game.txt`
has no `paint_kits` block (only "Paintkit 391"-style stub names inside collections) and
`tf_english.txt` has no paintkit tokens. It is shipped to the client in the schema
overview payload (`paintkits`), which needs a Web API key or a GC session.

The bundled table is the community mirror from
`glencoco1337/node-tf2-static-schema` (`static/paint-kits.json`, 525 entries), so
"Paintkit 391" displays as "Smissmas Sweater War Paint".

War paints still have **no backpack icon**: the tool defs carry no `image_inventory`, and
the swatch is rendered by the game from `scripts/items/paintkits_master.txt`, whose keys
are internal kit names ("concealedkiller_pistol_redrockroscoe") with no public link to the
numeric ids. Nothing is invented here - the cells fall back to the empty-slot look.

## Icon sources beyond the VPK (`itempedia.tf`)

War paints, unusual effects and a few oddities have **no backpack texture in the game**:
a war paint's in-game icon is the `paintkit_tool` model, and Valve's own economy images are
pre-rendered behind an unguessable hash. `itempedia.tf` publishes the same renders under a
predictable path, and its MIT-licensed userscript (juliarose/steam-trade-offer-enhancer) is
what pointed at it:

- `https://itempedia.tf/assets/warpaint/<defindex>.png` - the actual war paint pattern
  (verified: 16391 = Smissmas Sweater, 16390 = Dragon Slayer, both 512x512)
- `https://itempedia.tf/assets/particles/<effect_id>_94x94.png` - unusual particle effects
- `https://itempedia.tf/assets/items/item_<defindex>.png` - generic item renders

Images are downloaded on demand into `cache/icons/` (never committed to the repo) and are
Valve-derived artwork served by a third party - attribution, not redistribution.

## War paint grades

A war paint's grade (Civilian / Freelance / Mercenary / Commando / Assassin / Elite) is
**not** a field on the paint def. The defs are all Unique and carry no
rarity; the grade is only expressed by which rarity bucket of `item_collections` the
"Paintkit N" stub sits in:

    "item_collections" { "UniqueFreeSkins_collection" { "items" { "mythical" { "Paintkit 391" "10" } } } }

`schema.paint_grade()` reads that, and the colours come from `resource/clientscheme.res`
(`ItemRarity*`), which match the wiki's grade table:

    common    CIVILIAN    176 195 217   (#B0C3D9)
    uncommon  FREELANCE    94 152 217   (#5E98D9)
    rare      MERCENARY    75 105 255   (#4B69FF)
    mythical  COMMANDO    136  71 255   (#8847FF)
    legendary ASSASSIN    211  44 230   (#D32CE6)   <- schema key legendary, display Assassin
    ancient   ELITE       235  75  75   (#EB4B4B)   <- schema key ancient,   display Elite

Verified: 16391 Smissmas Sweater = mythical (Commando), 16390 Dragon Slayer = ancient.

## Decorated weapons

A decorated weapon stores only a paintkit id (attribute 834). Everything else comes from the
war paint item that carries that kit:

- the paint def's `paintkit_proto_def_index` gives the reverse map (kit -> war paint defindex)
- the skin name comes from `assets/paintkits.json` (kit id -> name)
- the grade comes from `item_collections`, and the border uses the grade colour, not the flat
  Decorated white
- the artwork comes from `https://itempedia.tf/assets/warpaint/<warpaint defindex>.png`

Older kits are listed in `item_collections` under their material name
(`powerhouse_stickybomblauncher_liquidasset`), newer ones as `Paintkit 391`; both are read.

## Painted-weapon renders

There is no painted-weapon image in Valve's files: the TF2 client draws decorated weapons by
rendering the model with the warpaint material, so the backpack icon has no static asset. The
closest available renders are published by scrap.tf:

`https://scrap.tf/img/items/warpaint/<weapon defindex>_<paintkit>_<wear>_<style>.png`

- paintkit: attribute 834 (`paintkit_proto_def_index`)
- wear: attribute 749 (`texture_wear_default`, float -> Factory New 1 .. Battle Scarred 5)
- style: 0

An unknown combination answers with a ~600 byte "?" placeholder; the icon loader treats
anything under 1500 bytes as a miss and falls back to the war paint artwork on itempedia.

## Custom item decals

Objectors/Flair! carry a decal id split over attributes 152 (low 32 bits) and 227 (high 32).
The halves can be combined either way round, so both are tried.

Resolving it to an image needs the Steam Web API:

`GET https://api.steampowered.com/ISteamRemoteStorage/GetUGCFileDetails/v1/?key=<key>&ugcid=<id>&appid=440`

The `data.url` field is the CDN file, which is then downloaded and cached as
`cache/icons/ugc_<id>.rgba`. The key is read from `STEAM_WEB_API_KEY` or
`cache/steam_web_api_key.txt`. Everything else in the app works without it.

The alternative without a key is the client's own ISteamRemoteStorage interface (that is what
the game uses), which means adding the interface and its async UGC download to `session.rs`.
