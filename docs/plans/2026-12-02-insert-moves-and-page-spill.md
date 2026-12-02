# Insert-Style Moves and Page Spill Implementation Plan

> **For Hermes:** Use subagent-driven-development skill to implement this plan task-by-task.

**Goal:** Multi-item drops become inserts (occupants slide forward one slot at a time) and a drop near the end of a page spills onto the next page instead of losing the items that don't fit.

**Architecture:** All of it lives in `Editor::move_selection_to` in `app/src/editor.rs`. Today it detaches the selection, then collects *already-free* slots after the drop point and `zip`s them with the ids — anything past the last free slot is silently dropped, and occupied destination slots are skipped instead of pushed. The rewrite builds the result in a scratch `BTreeMap`, cascading each displaced occupant to the next free slot (searching forward, then wrapping), and only commits when every id has a home. The UI drop path in `app/src/ui.rs` already calls this function, so it only needs to report the drop page correctly.

**Tech Stack:** Rust 2021, egui 0.31, `cargo test` (54 tests today).

---

## Root cause (verified by reading the code)

`app/src/editor.rs:168` `move_selection_to`:

```rust
let target_slots: Vec<u32> = (start_slot..=self.slots)
    .filter(|s| !self.layout.contains_key(s))
    .take(ids.len())
    .collect();
for (id, slot) in ids.iter().zip(target_slots) {   // <-- zip truncates
    self.layout.insert(slot, *id);
}
```

Two defects, both user-visible:

1. **Items vanish** (bug B). `target_slots` can be shorter than `ids` — drop 5 items at slot 48 of a page ending at 50 and only 3 slots exist from 48..=50; `zip` stops early, and because the ids were already removed from `layout` in the detach step above, the remaining items are gone from the plan entirely.
2. **Occupied targets are skipped, not pushed** (bug A). `.filter(|s| !contains_key(s))` means a drop on a full page scatters the selection into whichever holes exist later in the bag, and moving a selection onto a page that already has items leaves the page looking unchanged apart from a few strays far away.

Required behaviour, in the user's words: *"just move that item over one slot, if the other slot is also gonna be an item, keep moving it until there isn't"*, and a drop near the last slot must continue *"on the next backpack page"*.

---

### Task 1: Regression test — a drop at the page edge spills instead of losing items

**Objective:** Pin bug B before touching the implementation.

**Files:**
- Modify: `app/src/editor.rs:419-600` (`mod tests`)

**Step 1: Add the failing test**

Append inside `mod tests` in `app/src/editor.rs`:

```rust
    /// Bug: select 5 items, drag the first onto slot 48 of a 50-slot page - the three
    /// that no longer fit were silently dropped from the layout instead of spilling
    /// onto the next page.
    #[test]
    fn multi_drop_at_page_edge_spills_to_next_page() {
        // page 1 fully packed: ids 1..=50 sit on slots 1..=50
        let mut e = editor((1..=50u64).map(|i| item(i, 200, "scout", "primary", true, true)).collect());
        e.slots = 300;

        // select the last five items of page 1 and drop them on slot 48
        for id in 46..=50u64 {
            e.selection.insert(id);
        }
        let before = e.layout.len();
        e.move_selection_to(48);

        assert_eq!(e.layout.len(), before, "no item may be lost");
        for slot in 48..=52u32 {
            assert!(e.layout.contains_key(&slot), "slot {slot} should be filled by the spill");
        }
        // slots 51/52 are page 2
        assert_eq!(editor_page(51), 2);
        assert_eq!(editor_page(52), 2);
        // and nothing else moved
        for slot in 1..48u32 {
            assert_eq!(e.layout[&slot], slot as u64);
        }
    }

    fn editor_page(slot: u32) -> u32 {
        (slot - 1) / super::SLOTS_PER_PAGE + 1
    }
```

**Step 2: Run it — must fail**

```bash
cd <repo>/app
cargo test multi_drop_at_page_edge_spills_to_next_page -- --nocapture
```

Expected: FAIL at `no item may be lost` (layout.len() is 48, not 50).

**Step 3: Commit the failing test**

```bash
git add app/src/editor.rs
git commit -m "test: drop at a page edge must spill, not lose items"
```

---

### Task 2: Regression test — a move inserts and displaces occupants

**Objective:** Pin bug A. Dropping a selection onto occupied slots pushes those occupants forward, keeping their order.

**Files:**
- Modify: `app/src/editor.rs` (`mod tests`)

**Step 1: Add the failing test**

```rust
    /// Dropping three items on slots 2..4 must put them there and push the previous
    /// occupants forward one slot each - not scatter the new items into far-away holes.
    #[test]
    fn move_selection_inserts_and_displaces_occupants() {
        let mut e = editor((1..=10u64).map(|i| item(i, 200, "scout", "primary", true, true)).collect());
        e.slots = 300;
        // items 1,2,3 are already on slots 1,2,3; select 8,9,10 and move them to slot 1
        for id in 8..=10u64 {
            e.selection.insert(id);
        }
        e.move_selection_to(1);

        assert_eq!(e.layout.len(), 10, "no item may be lost");
        // the selection occupies 1..=3 in its original relative order
        assert_eq!(e.layout[&1], 8);
        assert_eq!(e.layout[&2], 9);
        assert_eq!(e.layout[&3], 10);
        // the three occupants of 1..=3 are pushed to 4,5,6
        assert_eq!(e.layout[&4], 1);
        assert_eq!(e.layout[&5], 2);
        assert_eq!(e.layout[&6], 3);
        // untouched tail
        assert_eq!(e.layout[&7], 4);
    }
```

**Step 2: Run it — must fail**

```bash
cargo test move_selection_inserts_and_displaces_occupants -- --nocapture
```

Expected: FAIL at `e.layout[&1] == 8` (today item 8 lands on the first *free* slot after 1, which is 11 with the old algorithm, or 4 depending on holes).

**Step 3: Commit**

```bash
git add app/src/editor.rs
git commit -m "test: moving a selection onto occupied slots must displace them"
```

---

### Task 3: Add the free-slot search helper

**Objective:** One place that answers "the next free slot after N, wrapping at the end of the bag".

**Files:**
- Modify: `app/src/editor.rs:147` (just above `place`) or immediately after it

**Step 1: Write the helper**

```rust
    /// First free slot strictly after `slot`, wrapping around the end of the bag.
    ///
    /// `taken` is the layout being built, not `self.layout`, so the search agrees with
    /// the insertion that is still in progress.
    fn next_free_after(slots: u32, slot: u32, taken: &BTreeMap<u32, u64>) -> Option<u32> {
        (slot + 1..=slots)
            .chain(1..slot)
            .find(|s| !taken.contains_key(s))
    }
```

**Step 2: Add a unit test for it**

```rust
    #[test]
    fn next_free_after_wraps() {
        let mut taken = BTreeMap::new();
        taken.insert(3u32, 1u64);
        taken.insert(4u32, 2u64);
        // 5 is free
        assert_eq!(Editor::next_free_after(5, 4, &taken), Some(5));
        // nothing after 5 -> wraps to 1
        assert_eq!(Editor::next_free_after(5, 5, &taken), Some(1));
        // a full bag has nowhere to go
        let full: BTreeMap<u32, u64> = (1..=5).map(|s| (s, s as u64)).collect();
        assert_eq!(Editor::next_free_after(5, 2, &full), None);
    }
```

**Step 3: Run**

```bash
cargo test next_free_after_wraps -- --nocapture
```

Expected: PASS.

**Step 4: Commit**

```bash
git add app/src/editor.rs
git commit -m "feat: next_free_after helper for displacement moves"
```

---

### Task 4: Rewrite `move_selection_to` as an insert

**Objective:** Make Tasks 1 and 2 pass without breaking the 54 existing tests.

**Files:**
- Modify: `app/src/editor.rs:168-190` (replace the whole function body)

**Step 1: Replace the function**

```rust
    /// Move the selection so it starts at `start_slot`.
    ///
    /// This is an **insert**, not a hunt for free slots: the selection takes
    /// `start_slot..start_slot + n`, and any item already sitting there is pushed one slot
    /// forward - repeatedly, until it lands on a free slot. A drop near the end of a page
    /// therefore spills onto the next page instead of evaporating, and nothing is ever
    /// removed from the layout without being re-placed.
    pub fn move_selection_to(&mut self, start_slot: u32) {
        if self.selection.is_empty() || start_slot == 0 || start_slot > self.slots {
            return;
        }

        let mut ids: Vec<u64> = self.selection.iter().copied().collect();
        // stable order by the slot they currently occupy
        ids.sort_by_key(|id| self.slot_of(*id).unwrap_or(u32::MAX));

        // build the new layout first; only commit when every id has a home
        let mut next = self.layout.clone();
        for id in &ids {
            if let Some(slot) = next.iter().find(|(_, v)| *v == id).map(|(s, _)| *s) {
                next.remove(&slot);
            }
        }

        let mut slot = start_slot;
        for id in &ids {
            // displace whatever sits on the target slot, one slot at a time
            while let Some(occupant) = next.get(&slot).copied() {
                match Self::next_free_after(self.slots, slot, &next) {
                    Some(free) => {
                        next.remove(&slot);
                        next.insert(free, occupant);
                    }
                    // the bag is packed - refuse the whole move, leave the plan untouched
                    None => return,
                }
            }
            next.insert(slot, *id);
            slot = if slot < self.slots { slot + 1 } else { 1 };
        }

        self.layout = next;
    }
```

**Step 2: Run the two regression tests**

```bash
cargo test multi_drop_at_page_edge_spills_to_next_page move_selection_inserts_and_displaces_occupants -- --nocapture
```

Expected: both PASS.

**Step 3: Run the whole suite**

```bash
cargo test
```

Expected: `test result: ok. 57 passed` (54 existing + 3 new).

**Step 4: Commit**

```bash
git add app/src/editor.rs
git commit -m "fix: moves insert and displace instead of dropping items that do not fit"
```

---

### Task 5: Invariant test — a move never changes the item set

**Objective:** Prove there is no remaining path where an item can disappear, across every drop position.

**Files:**
- Modify: `app/src/editor.rs` (`mod tests`)

**Step 1: Write the sweep test**

```rust
    /// Every drop position, with a selection of every size, must keep the exact same set
    /// of items - just possibly in different slots.
    #[test]
    fn move_never_loses_or_duplicates_items() {
        for n in 1..=12u64 {
            for count in 1..=n {
                for start in [1u32, 2, 47, 48, 49, 50, 51, 99, 100, 149, 150] {
                    let mut e = editor(
                        (1..=n).map(|i| item(i, 200, "scout", "primary", true, true)).collect(),
                    );
                    e.slots = 150;
                    // leave a hole pattern so displacements have somewhere to land
                    for hole in [5u32, 27, 60, 88, 120, 149] {
                        e.layout.remove(&hole);
                    }
                    let before: std::collections::BTreeSet<u64> =
                        e.layout.values().copied().collect();

                    let ids: Vec<u64> = e.layout.values().copied().take(count as usize).collect();
                    e.selection = ids.iter().copied().collect();
                    e.move_selection_to(start);

                    let after: std::collections::BTreeSet<u64> =
                        e.layout.values().copied().collect();
                    assert_eq!(before, after, "n={n} count={count} start={start}");
                    assert_eq!(e.layout.len(), before.len());
                }
            }
        }
    }
```

**Step 2: Run it**

```bash
cargo test move_never_loses_or_duplicates_items -- --nocapture
```

Expected: PASS. If it fails on a packed layout, that is the `None => return` branch refusing — acceptable by design, but the assertion would catch it only if a refusal dropped items, which it cannot.

**Step 3: Commit**

```bash
git add app/src/editor.rs
git commit -m "test: moves preserve the item set at every drop position"
```

---

### Task 6: Report the page the drop actually landed on

**Objective:** After an insert the dragged item may not be the first id placed, so "follow the items" must use the drop slot, not `slot_of(dragged)`.

**Files:**
- Modify: `app/src/ui.rs:1452-1471` (the drop block inside `r.contains_pointer()`)

**Step 1: Change the page follow**

```rust
                                    // follow the items: a drop that spills onto the
                                    // next page must not look like they vanished
                                    let page_hit = (pos - 1) / SLOTS_PER_PAGE + 1;
                                    self.page_plan = page_hit;
                                    self.message = format!(
                                        "moved {n} item(s) to page {page_hit}, slot {pos}"
                                    );
```

(`SLOTS_PER_PAGE` is already imported from `crate::editor` in `ui.rs`; check the existing `use` line at the top of the file and add it there if missing.)

**Step 2: Build**

```bash
cd <repo>/app && cargo build --release
```

Expected: no warnings about unused variables (`id` and `slot_of` may now be unused in that block — if so, drop the `if let Some(slot) = e.slot_of(id)` wrapper entirely).

**Step 3: Commit**

```bash
git add app/src/ui.rs
git commit -m "fix: follow the drop slot, not the dragged item, when a move spills"
```

---

### Task 7: Verify in the demo build

**Objective:** Confirm both behaviours by hand in a 2000-item demo bag (40 pages).

**Files:** none — manual verification.

**Step 1: Launch the demo**

```bash
cd <repo> && ./app/target/release/tf2-sorter.exe demo
```

**Step 2: Check bug B**

- Page 1, drag-select the last five items of the page (Shift-click the fifth-to-last, then the last).
- Drag the first of them onto the last slot of the page.
- Expected: message `moved 5 item(s) to page 1, slot 46` (or wherever dropped); the overflow is visible on page 2 — nothing is missing from the total count in the header.

**Step 3: Check bug A**

- Select three items on a later page, drag them onto a *fully occupied* row on page 1.
- Expected: the three land where dropped, the row's previous occupants shift forward one slot each, and no item leaves the bag.

**Step 4: Confirm the total**

The header shows `n items` in the bag; that number must not change after either operation.

---

### Task 8: Refresh the release

**Objective:** Ship the fix so the friend's build has it.

**Files:** none.

```bash
cd <repo>
cp -f app/target/release/tf2-sorter.exe "TF2 Sorter.exe"
git tag -d v0.1.0 && git push origin :refs/tags/v0.1.0
git tag -a v0.1.0 -m "v0.1.0 - first release" && git push origin v0.1.0
cd ../_release && rm -rf TF2-Inventory-Manager-v0.1.0 && mkdir -p TF2-Inventory-Manager-v0.1.0
cp "<repo>/TF2 Sorter.exe" TF2-Inventory-Manager-v0.1.0/
cp "<repo>/README.md" TF2-Inventory-Manager-v0.1.0/
python3 -c "
import zipfile, os
root='TF2-Inventory-Manager-v0.1.0'
with zipfile.ZipFile('TF2-Inventory-Manager-v0.1.0-win64.zip','w',zipfile.ZIP_DEFLATED) as z:
    for dp,_,fs in os.walk(root):
        for f in fs: p=os.path.join(dp,f); z.write(p,p)
"
cd <repo>
git archive --format=zip --prefix=tf2-inventory-manager-0.1.0/ -o ../_release/tf2-inventory-manager-0.1.0-source.zip HEAD
gh release upload v0.1.0 ../_release/TF2-Inventory-Manager-v0.1.0-win64.zip ../_release/tf2-inventory-manager-0.1.0-source.zip --clobber
```

Expected: `gh release view v0.1.0` lists both assets.

---

## Decisions taken (and why)

- **Insert, not swap, for multi-item moves.** Swapping N items pairwise is ambiguous when N > 1 (what does item *i* swap with?) and it is not what the user described. Displacement preserves the relative order of both groups and matches the "move it over one slot" mental model. Single-item drops keep `place()`'s swap semantics — that is genuine TF2 behaviour and users expect the swap.
- **Atomic commit.** The old code mutated `self.layout` while it decided where things go, which is precisely how the items got lost. The new code builds `next` and assigns at the end; the only early return leaves the original untouched.
- **Wrap at the end of the bag.** With 4000 items the bag is rarely full, but when it is, wrapping keeps the operation total instead of refusing. A `None` from `next_free_after` means genuinely no space and the move is a no-op.
- **No change to `move_selection_to_page`** — it already computes `(page-1) * 50 + 1` and calls this function, so it inherits the fix.
</content>
