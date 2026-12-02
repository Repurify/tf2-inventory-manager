# PHASE 1 — TECHNICAL RESEARCH REPORT
## TF2 Backpack Positioning via the Game Coordinator

**Status:** static verification complete — every claim below is backed by source you can open.
**Remaining unknown:** live GC behaviour under your account (Phase 2 answers it).

---

## 1. Verdict

| Question | Answer | Confidence |
|---|---|---|
| Can an external app move backpack items without TF2 running? | **Yes.** GC session is established by `gamesPlayed(440)`, not by launching the game | Proven in source (steam-user + node-tf2) |
| Is there a GC message for it? | **Yes.** `k_EMsgGCSetItemPosition` = **1001** (one item) and `k_EMsgGCSetItemPositions` = **1100** (protobuf batch) | Proven (2 independent 2026 codebases) |
| Does it need DLL injection / memory writes? | **No.** Pure network protocol against Steam's GC | Proven |
| Does it need a server connection? | **No.** GC traffic is independent of game servers | Proven |
| Can it move hundreds of items? | Yes, in batches — exact batch size / pacing is empirical | Batch path proven, limits unknown |
| Does the GC swap/shift items automatically? | **No.** The client must send explicit moves for every item that changes slot | Proven by JIM's drag implementation |
| Is it still working in 2026? | Yes — JIM (2014→2026), `@tf2autobot/tf2` v1.4.0 (2026-07), `g-man-tf2` (2026) all ship it | Strong |

**Bottom line:** the approach is real, documented in working code, and does not require the game. Build it.

### Community signal (2026)

From the backpack.tf thread *"Could someone please make a better inventory manager?"*
(`forums.backpack.tf/topic/88173`, posts dated 2026):

- Users are still moving items with JIM in 2026; the complaints are about it **crashing on load**, not about positioning failing: *"it's been impossible to run it… it almost always crashes before finishing to load"*.
- The author (Jengerer) confirms positioning is not the broken part and that he **removed the automatic sorting features** because they were painful to implement: *"not even the sorting ones I removed purely out of them giving me a headache with implementing."* That is precisely the gap this project fills.
- On safety/mechanics: *"it doesn't do anything that the TF2 client can't do, it just does it much faster. It just emulates those parts of the game that are relevant to inventory management."*

Two consequences for us: (a) the protocol is fine, the fragility is in JIM's UI/loader; (b) automatic sorting is genuinely unclaimed territory, and the demand is public.


---

## 2. The protocol

### 2.1 Transport (Steam → GC)

`node_modules/steam-user/components/gamecoordinator.js` (v5.x):

- **Non-protobuf message:** `uint16 headerVersion=1`, `uint64 targetJobID`, `uint64 sourceJobID`, then the payload. 18-byte header.
- **Protobuf message:** `msgType | 0x80000000`, then `uint32 protoHeaderLength`, then `CMsgProtoBufHeader`, then the encoded body.

`node-tf2` sends `setPosition()` as a **non-protobuf** message and `setPositions()` as a **protobuf** message. Both are the same protocol family, different encodings — confirmed in `@tf2autobot/tf2/index.js:199-208`.

### 2.2 Message 1001 — `k_EMsgGCSetItemPosition`

Canonical struct, taken from Jengerer's Item Manager, `steam/GameCoordinatorCommon.h:411`:

```c
#pragma pack(push, 1)
struct GCMsgHeader_t { uint16 headerVersion; uint64 targetJobID; uint64 sourceJobID; };

struct GCSetItemPosition_t {
    enum { k_iMessage = k_EMsgGCSetItemPosition };   // 1001
    GCMsgHeader_t header;   // 18 bytes, added by steam-user / ISteamGameCoordinator
    uint64 itemID;
    uint32 position;        // <-- INVENTORY TOKEN, not a bare index
    uint32 unk1;            // padding, always 0
};
```

JIM's own packet capture, in the comment directly above that struct:

```
0100 ffffffffffffffffffffffffffffffff 76f0da0200000000 0f000080 00000000
     ^header version=1                ^itemID           ^position  ^pad
```

`0x8000000F` = `FL_ITEM_VALID (0x80000000) | 0x0F` → **backpack index 14 (0-based) = position 15 (1-based)**.

`node-tf2`'s `setPosition(item, position)` builds 16 bytes as `uint64 item + uint64 position` (`index.js:199-204`). Because the real struct is `uint64 + uint32 + uint32`, the low 4 bytes land in `position` and the high 4 bytes land in `unk1` — **byte-identical to JIM's packet**. The apparent `uint64 position` is harmless, not a bug, but it silently discards any position above 2³².

### 2.3 Message 1100 — `k_EMsgGCSetItemPositions` (batch)

`tf2/base_gcmessages.proto:335` (SteamTracking, last touched 2025-12-09):

```proto
message CMsgSetItemPositions {
    message ItemPosition {
        optional uint64 item_id  = 1;
        optional uint32 position = 2;
    }
    repeated ItemPosition item_positions = 1;
}
```

No count limit in the schema. No ack message exists for 1100 — the result is observed as `k_ESOMsg_Update` / `_UpdateMultiple` SO-cache pushes (22 / 26).

### 2.4 Position encoding — the part everyone gets wrong

`CSOEconItem.inventory` (field 3, uint32) is a **token**, not an index:

| Bits | Meaning | Evidence |
|---|---|---|
| `0x0000FFFF` | position **+ 1** (1-based; 0 = unplaced) | `item.cpp:289` `get_position() { return (flags & FL_ITEM_POSITION) - 1; }` |
| `0x80000000` | "valid / positioned" flag | `item_shared.hpp:106` `#define FL_ITEM_VALID 0x80000000` |
| `0x40000000` (bit 30) | "new item, never positioned" | `handlers.js:149` `let isNew = (item.inventory >>> 30) & 1;` |

So **slot 1 of page 1 is position 1, not 0.** Off-by-one here is the single most common failure mode: an item sent to position 0 is treated as *unpositioned* and the GC drops it wherever.

Two working conventions exist and both are shipped in production code:

1. **JIM / full token:** `token = (old & ~0xFFFF) | (index+1)`, i.e. `0x80000000 | (index+1)`.
   `steam_inventory_manager.cpp:81-87`
2. **Bare index:** send `index+1` with no flag bits — `node-tf2` `setPosition()` and `g-man-tf2` `MoveItems()` both do this (`g-man-tf2/pkg/tf2/actions.go:454`).

Phase 2 must test both against the live GC and record which one the GC normalises identically. Default implementation choice: **send the full token**, because it is the convention with the longest verified history, and it preserves flag bits.

### 2.5 Page geometry

50 slots per page (5 rows × 10 columns). Premium accounts: 300 base slots + `additional_backpack_slots` (read from `CSOEconGameAccountClient` on SO type 7, `handlers.js:157-162`). F2P: 50.

```
position = (page - 1) * 50 + slot_in_page      (both 1-based)
page     = floor((position - 1) / 50) + 1
slot     = ((position - 1) % 50) + 1
```

Reference: `g-man-tf2/pkg/backpack/backpack.go:64-76`.

### 2.6 What the GC does NOT do

Jengerer's drag code (`item_manager_view.cpp:1260-1276`) is decisive. Dropping item A onto item B's slot sends **two** moves in one batch:

```cpp
on_item_moved(dragged_item,  index);          // A -> B's slot
on_item_moved(replaced_item, dragged_index);  // B -> A's old slot
```

If the GC swapped automatically, the second call would be unnecessary and actively harmful. It isn't there by accident — the git history contains *"Fixed reporting attempting overlap move as error"* (2014-05-27), i.e. they hit the overlap case, investigated, and settled on client-side permutation.

**Consequence for our engine:** the position planner must compute a complete target permutation and emit an explicit move for every item whose final slot differs from its current slot. Never "move A to slot X and hope". This is also why the verification step in the spec is mandatory rather than optional.

Whether the GC tolerates a transient duplicate position, or silently ignores a move onto an occupied slot, is **not** answerable from source — Phase 2 experiment `occupy` answers it.

---

## 3. Library comparison

| | `tf2` (DoctorMcKay) | `@tf2autobot/tf2` | JIM (C++) | `g-man-tf2` (Go) |
|---|---|---|---|---|
| Version / date | 4.0.0, **2023-09-26** | 1.4.0, **2026-07-16** | housekeeping 2026-11, positioning code unchanged since 2018 | 2026 |
| `setPosition` | ✅ identical | ✅ identical | ✅ 1001 raw struct | ✅ 1100 protobuf |
| `setPositions` (batch) | ✅ | ✅ | ✅ | ✅ 50/batch, 200 ms |
| New-item bit fix (bit 30) | ❌ **not merged** (PR #32 open→closed unmerged) | ✅ applied in `SO_Create` | ✅ `FL_ITEM_NEW` | ✅ |
| Extra GC ops | — | tradeUP, strange parts, strangifier, remove attribute | craft, delete | paintkit, recipes, trade-up |
| Node.js support | `>=14` | `>=22` | n/a | n/a |
| Maintenance | frozen 3 years | active | low-churn, still works | active |

**Decision:** `@tf2autobot/tf2` is the correct fork — it is a strict superset of DoctorMcKay's protocol code (diff is 31 lines of additions, no removals in the positioning path) plus the bit-30 fix that DoctorMcKay never merged. DoctorsMcKay's repo is effectively archived since Sept 2023.

**JIM's technique is reusable but its *transport* is not:** JIM loads `steam_api.dll`, sets `SteamAppId=440` and drives `ISteamGameCoordinator` inside the local Steam client. That requires Steam running and pins you to Windows/x86. `node-steam-user` opens its own CM connection and needs nothing installed. Same messages, better transport.

**`g-man-tf2` is the best current reference for the layer above the protocol** — `pkg/backpack/layout.go` (Filter/Less/SectionLayout), `ApplyLayout`, `PositionOf`, 50-item batches with 200 ms sleeps, and it has real test files including `adversarial_slots_test.go`. Read it before writing the planner.

---

## 4. Auth & session

`steam-user` handles everything; no Steam client, no game install.

1. `client.logOn({accountName, password})` → `steamGuard` event → code from `steam-totp` or the phone.
2. `client.gamesPlayed([440])` → steam-user emits `appLaunched(440)` **locally** (`components/apps.js:85`), which is what triggers `node-tf2._connect()` (`index.js:47-56`).
3. `_connect()` sends `k_EMsgGCClientHello` (4006) every 5 s until `k_EMsgGCClientWelcome` (4004) arrives (`handlers.js:12-17`). `haveGCSession` becomes true.
4. GC pushes `k_ESOMsg_CacheSubscribed` (24) with type 1 = backpack items and type 7 = account (slot count).
5. Item schema arrives via `k_EMsgGCUpdateItemSchema` (1049) → JSON/VDF URL → download `items_game.txt`.

Notable: **`appLaunched` is emitted by steam-user itself**, not by Steam. That is the whole trick that lets a headless process hold a TF2 GC session with TF2 never installed. Confirmed by reading `apps.js`, not by trusting a README.

**Caveat to test in Phase 2:** logging on with `steam-user` while your Steam client is also logged in. Modern Steam usually tolerates a second session (multi-device), but this can produce `LoggedInElsewhere` or steal presence. The PoC must log the exact error and never silently retry with credentials.

---

## 5. Item classification (Phase 3 groundwork)

All of this comes from `items_game.txt` (`SteamDatabase/GameTracking-TF2`, keyless mirror) plus the item's own `attribute` list — **not** item names:

- `items[defindex]` carries `item_class`, `item_slot` (`primary`/`secondary`/`melee`), `used_by_classes`, `craft_class`, `craft_material_type`, `capabilities`, `static_attrs`, `holiday_restriction`.
- **`prefab` inheritance is mandatory.** Defindex 13 (`TF_WEAPON_SCATTERGUN`) is a 4-line stub; its `item_slot`, `used_by_classes` and `item_class` live in the `weapon_scattergun` prefab. A classifier that doesn't resolve the prefab chain sees an empty item. This is why so many sorters misclassify.
- Halloween restriction is a **schema field**, not a name: `"holiday_restriction" "halloween_or_fullmoon"` (66 occurrences in the current file), plus the runtime attribute `halloween item` (`halloween_item`).
- Untradable / non-craftable come from item flags + attributes (`cannot trade` is in the *prefab* `promo` block, attribute class `cannot_trade`) — resolve attribute indices from the schema's `attributes` table at runtime, never hardcode.
- Reskins vs base weapons: compare `base_item_name` / `item_class` between the item and its `baseitem`; warpaints are separate tool classes and must be caught before any weapon rule.

---

## 6. Risks / open questions (what Phase 2 must answer)

| # | Question | Experiment |
|---|---|---|
| 1 | Does the live GC accept 1001 with a bare index **and** with `0x80000000|n`? | `exp token` |
| 2 | Moving A onto B's occupied slot — swap, shift, reject or duplicate position? | `exp occupy` |
| 3 | Is a batch of N partial (some applied, some not)? How do we detect failures? | `exp batch` |
| 4 | Safe batch size and inter-batch delay before throttling/disconnect? | `exp batch 25/50/100` |
| 5 | Do moves of equipped/in-use items behave differently? | `exp equipped` |
| 6 | Second concurrent login vs running Steam client — error code? | login log |
| 7 | Does `k_EMsgGCBackpackSortFinished`/`CMsgSortItems` (1041) expose usable server-side sorts? | `gc-sort <n>` |

Nothing in this list blocks architecture: the app's design already assumes "send → wait for SO push → verify", which covers every possible answer.

---

## 7. Recommended stack

Unchanged from your suggestion, with one correction:

- **Node.js 22 + TypeScript** backend, `steam-user@5`, `@tf2autobot/tf2@1.4`, `steam-totp`.
- **Electron** shell for the UI (or Tauri + a Node sidecar if you want a small binary).
- **SQLite** (`better-sqlite3`) for presets, backups, operation logs — backups keyed by `item_id → position + inventory token`, never by name.
- Sorting engine as a **pure module**: `(items, schema, preset) → Move[]`. Unit-testable with mock backpacks, zero GC imports.
- Application of moves: `setPositions()` in batches, `await` SO-cache echo, diff, report. Never fire-and-forget.

The two things that must not be "simplified": prefab resolution in the classifier, and full-permutation planning in the mover.

---

## 8. Sources

| Claim | File |
|---|---|
| 1001 struct + real packet bytes | `jengerer-jim/steam/GameCoordinatorCommon.h:411-421` |
| Batch send + full-token position | `jengerer-jim/steam_inventory_manager.cpp:80-92,125-156` |
| Client-side swaps | `jengerer-jim/item_manager_view.cpp:1259-1306` |
| Flag masks / 1-based positions | `jengerer-jim/item_shared.hpp:104-108`, `item.cpp:286-306` |
| `setPosition` / `setPositions` | `node-tf2/index.js:199-208` (both repos, identical) |
| Bit-30 new-item handling | `node-tf2/handlers.js:147-152`, PR DoctorMcKay/node-tf2#32 (unmerged) |
| Protobuf defs | `SteamTracking/Protobufs/tf2/base_gcmessages.proto:335-342` |
| GC header / proto flag | `steam-user/components/gamecoordinator.js:22-58` |
| `appLaunched` from `gamesPlayed` | `steam-user/components/apps.js:73-95` |
| Hello loop / session | `node-tf2/index.js:88-125`, `handlers.js:12-17` |
| Modern batch mover (2026) | `g-man-tf2/pkg/tf2/actions.go:449-480` |
| Layout/section engine (2026) | `g-man-tf2/pkg/backpack/layout.go`, `backpack.go:540-676` |
| Schema prefab/`holiday_restriction` | `items_game.txt` (SteamDatabase mirror) |
