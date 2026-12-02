# PHASE 2 — LIVE RESULTS

Run against the real TF2 Game Coordinator on 2026-12-01, on a test account,
using the **local Steam session** (no password, no Steam Guard, no second login).
475 items / 600 slots / 12 pages.

Every number below came out of the GC, not out of a mock.

---

## 1. The local-session bridge works

`steam_api64.dll` + `ISteamGameCoordinator001`, driven over FFI (`src/localbridge.js`):

```
SteamAPI_Init()                                          -> true
SteamInternal_FindOrCreateUserInterface(hUser,
    "SteamGameCoordinator001")                           -> ok
vtable[0] SendMessage / [1] IsMessageAvailable
         / [2] RetrieveMessage                          -> ok
```

- Needs `steam_appid.txt` (or `SteamAppId=440`) in the working directory.
- Needs Steam **running and logged in**; TF2 **closed**, otherwise appid 440 is busy.
- `SteamAPI_Init()` printed `SteamInternal_SetMinidumpSteamID: Caching Steam ID: <steamid64>`,
  so the client handed us its own session. **No credentials were used at any point.**
- The SteamID is *not* readable from `ISteamUser` by symbol name; the GC tells us in
  `CMsgSOCacheSubscriptionCheck.owner`. That is the reliable source.

## 2. Message envelope

Both directions use the same envelope on this interface:

```
[uint32 msgType | 0x80000000][uint32 protoHeaderLen][protoHeader][payload]
```

Non-protobuf sends (1001) use the legacy 18-byte header instead
(`uint16 version=1`, `uint64 targetJobID`, `uint64 sourceJobID`).

## 3. Session + inventory

```
ClientWelcome           4004   version 11278981
CacheSubscriptionCheck    27   version 724565171056935  owner <steamid64>
UpdateItemSchema        1049   items_game URL
CacheSubscribed           24   475 items, 600 slots
```

Reply to `CacheSubscriptionCheck` with `CMsgSOCacheSubscriptionRefresh` (28) carrying
`owner` → the GC pushes a full `CacheSubscribed`. Without the owner the refresh is
ignored (first attempt sent no owner and got nothing back).

## 4. Single move (1001) — works

```
item 16968037734: 227 -> 476   GC echoed 476   OK
                  476 -> 227   GC echoed 227   OK
```

Echo latency: **274 / 343 / 295 ms** → median **295 ms**. Roughly 3 single moves/second.

## 5. Encoding: raw index and full token are equivalent

| sent | result |
|---|---|
| raw `227` | accepted, landed 227 |
| `0x800000E3` | accepted, landed 227 |
| raw `600` | accepted, landed 600 |
| `0x80000258` | accepted, landed 600 |

The GC normalises both. Use the full token (`0x80000000 | pos`) so the flag bits are explicit.

## 6. ⚠ Occupied slot — the GC accepts a DUPLICATE, it does not swap

Moving A (position 1) onto B's slot (position 2):

```
A: position 2, token 0x80000002
B: position 2, token 0x80000002
conflict: position 2 -> [B, A]
```

No swap. No shift. No rejection. **Both items now claim slot 2.**

Consequences for the sorter, and they are hard requirements:

1. The planner must **never** emit a move into an occupied slot.
2. Sorting must be planned as a permutation resolved through **free slots** — move items
   into free space first, then into their final slots (a 15-puzzle, not a swap chain).
3. A dry-run validator must reject any plan containing a collision before a single
   message is sent.
4. The app should verify with a full cache refresh and repair any duplicate it finds.

A fresh `CacheSubscribed` after the restore showed A back at 1 and B at 2 — the GC does
resolve duplicates once a real move arrives, but leaving them in place is not acceptable
state to hand back to the user.

## 7. Batch (1100) — works

`exp freebatch 10`, one `CMsgSetItemPositions`, 10 items into 10 free slots:

```
batchSize 10   applied 10   failed 0
latency   4900 ms (send + settle + full refresh)
restore   10/10 restored
```

The protobuf batch path works through the local bridge exactly as it does through
steam-user.

## 8. ⚠ The echo is not a reliable success signal

During the occupy probe the restore move (A → 1) produced no `SO_Update` within the
settle window, so the local model still showed A at position 2 and reported `RESTORE FAILED`.
A fresh `CacheSubscribed` proved the move **had** in fact been applied.

So both directions are wrong:

- a sent packet is not a success ✅ (already known)
- **a missing echo is not a failure** ❌ (this is new)

Verification must be: send → wait → **request `CacheSubscribed`** → diff. The app should
never report a move as failed, or retry it, based on the echo alone.

---

## Answers to the open questions from Phase 1 §6

| # | Question | Answer |
|---|---|---|
| 1 | raw index vs token | Both accepted, identical result |
| 2 | occupied slot | **Duplicate position**, no swap/shift/reject |
| 3 | partial batches | Not observed — 10/10 applied; still verify every batch |
| 4 | safe batch size | ≥10 confirmed; use 50/batch with ~300–500 ms gaps |
| 5 | equipped items | Not yet run (`exp equipped`) |
| 6 | second login vs running client | Not needed — the local bridge makes login moot |
| 7 | server-side sorts | Not yet probed (`sort <n>`) |

## Rules carried into the Rust build

1. Local-session bridge is the default transport (no credentials, works while Steam is open).
2. Full-token encoding, 1-based positions.
3. Permutation planner with a free-slot staging area; reject colliding plans.
4. Verify by cache refresh, never by echo alone.
5. Batch 50, gap 400 ms, refresh between batches.
