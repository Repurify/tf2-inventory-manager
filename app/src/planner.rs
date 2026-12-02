//! Position planner.
//!
//! The live GC accepts a move into an occupied slot and simply leaves both items
//! claiming that slot (verified — see PHASE2-RESULTS.md §6). It never swaps or
//! shifts. So a plan must never target an occupied slot, and cycles must be
//! resolved through free slots, like a 15-puzzle.
//!
//! This module produces such a plan and proves it by simulation.

use anyhow::{bail, Result};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Move {
    pub item: u64,
    pub to: u32,
}

/// Build a collision-free sequence of moves that turns `current` into `desired`.
///
/// * `current` — slot -> item, the live backpack (slot numbers 1-based)
/// * `desired` — slot -> item, the target layout (only items that must move)
/// * `slots`   — total backpack capacity
pub fn plan(current: &BTreeMap<u32, u64>, desired: &BTreeMap<u32, u64>, slots: u32) -> Result<Vec<Move>> {
    let mut occupancy: BTreeMap<u32, u64> = current.clone();

    // item -> where it is now
    let mut pos: HashMap<u64, u32> = HashMap::new();
    for (slot, item) in current {
        if pos.insert(*item, *slot).is_some() {
            bail!("item {item} appears in more than one slot");
        }
    }

    // item -> where it must end up
    let mut target_of: HashMap<u64, u32> = HashMap::new();
    for (slot, item) in desired {
        if *slot == 0 || *slot > slots {
            bail!("target slot {slot} is outside the backpack (1..={slots})");
        }
        if target_of.insert(*item, *slot).is_some() {
            bail!("item {item} has more than one target slot");
        }
        if !pos.contains_key(item) {
            bail!("item {item} is not in the backpack");
        }
    }

    // two items must never be assigned the same target slot (a BTreeMap keyed by
    // slot cannot express that, but a caller-built map could be passed in as pairs)
    let mut taken: BTreeSet<u32> = BTreeSet::new();
    for slot in target_of.values() {
        if !taken.insert(*slot) {
            bail!("two items target slot {slot}");
        }
    }

    let mut pending: std::collections::HashSet<u64> = target_of
        .iter()
        .filter(|(item, slot)| pos.get(item) != Some(slot))
        .map(|(item, _)| *item)
        .collect();

    // slot -> the item that wants to end up there, so freeing a slot can immediately
    // release whoever was waiting for it (this is what keeps the loop linear)
    let mut want: HashMap<u32, u64> = HashMap::with_capacity(target_of.len());
    for (item, slot) in &target_of {
        want.insert(*slot, *item);
    }
    // free slots, lowest first: popping the lowest is O(log n) instead of scanning 1..=slots
    let mut free: BTreeSet<u32> = (1..=slots)
        .filter(|s| !occupancy.contains_key(s))
        .collect();

    let mut ready: std::collections::VecDeque<u64> = pending
        .iter()
        .copied()
        .filter(|item| !occupancy.contains_key(&target_of[item]))
        .collect();

    let mut out: Vec<Move> = Vec::with_capacity(pending.len());
    while !pending.is_empty() {
        if out.len() > 100_000 {
            bail!("planner did not converge");
        }

        if let Some(item) = ready.pop_front() {
            if !pending.contains(&item) {
                continue; // already placed via another path
            }
            let to = target_of[&item];
            let from = pos[&item];
            if to == from || occupancy.contains_key(&to) {
                continue;
            }
            occupancy.remove(&from);
            free.insert(from);
            occupancy.insert(to, item);
            free.remove(&to);
            pos.insert(item, to);
            pending.remove(&item);
            out.push(Move { item, to });
            if let Some(next) = want.get(&from) {
                if pending.contains(next) && !occupancy.contains_key(&target_of[next]) {
                    ready.push_back(*next);
                }
            }
            continue;
        }

        // deadlock: every remaining item's target is occupied, i.e. a cycle. Park one in
        // the lowest free slot to break it.
        let Some(scratch) = free.iter().next().copied() else {
            bail!("backpack is full ({slots} slots): {remaining} item(s) cannot be arranged without one empty slot",
                remaining = pending.len());
        };
        let item = *pending.iter().next().expect("pending is not empty");
        let from = pos[&item];
        occupancy.remove(&from);
        free.insert(from);
        occupancy.insert(scratch, item);
        free.remove(&scratch);
        pos.insert(item, scratch);
        out.push(Move { item, to: scratch });
        if let Some(next) = want.get(&from) {
            if pending.contains(next) && !occupancy.contains_key(&target_of[next]) {
                ready.push_back(*next);
            }
        }
        if !occupancy.contains_key(&target_of[&item]) {
            ready.push_back(item);
        }
    }

    Ok(out)
}

/// Replay a plan against a starting layout, refusing any move into an occupied slot.
/// Returns the final layout.
pub fn simulate(
    start: &BTreeMap<u32, u64>,
    moves: &[Move],
    slots: u32,
) -> Result<BTreeMap<u32, u64>> {
    let mut occ = start.clone();
    // item -> slot, maintained as moves are replayed; the old version scanned `occ` per move
    let mut where_is: HashMap<u64, u32> = occ.iter().map(|(s, i)| (*i, *s)).collect();
    for (n, m) in moves.iter().enumerate() {
        let from = *where_is.get(&m.item).ok_or_else(|| {
            anyhow::anyhow!("move {n}: item {} is not in the backpack", m.item)
        })?;
        if m.to == 0 || m.to > slots {
            bail!("move {n}: slot {} is outside 1..={slots}", m.to);
        }
        if let Some(other) = occ.get(&m.to) {
            bail!("move {n}: slot {} is still occupied by item {other}", m.to);
        }
        occ.remove(&from);
        occ.insert(m.to, m.item);
        where_is.insert(m.item, m.to);
    }
    Ok(occ)

}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(pairs: &[(u32, u64)]) -> BTreeMap<u32, u64> {
        pairs.iter().copied().collect()
    }

    #[test]
    fn already_sorted_produces_no_moves() {
        let cur = layout(&[(1, 10), (2, 20)]);
        let want = layout(&[(1, 10), (2, 20)]);
        assert!(plan(&cur, &want, 50).unwrap().is_empty());
    }

    #[test]
    fn swap_uses_a_free_slot_and_never_collides() {
        let cur = layout(&[(1, 10), (2, 20)]);
        let want = layout(&[(1, 20), (2, 10)]);
        let moves = plan(&cur, &want, 50).unwrap();
        assert_eq!(moves.len(), 3, "a swap needs a staging move: {moves:?}");
        let end = simulate(&cur, &moves, 50).unwrap();
        assert_eq!(end[&1], 20);
        assert_eq!(end[&2], 10);
    }

    #[test]
    fn three_cycle_resolves() {
        let cur = layout(&[(1, 10), (2, 20), (3, 30)]);
        let want = layout(&[(1, 20), (2, 30), (3, 10)]);
        let moves = plan(&cur, &want, 50).unwrap();
        let end = simulate(&cur, &moves, 50).unwrap();
        assert_eq!(end, want);
    }

    #[test]
    fn full_backpack_is_refused() {
        let cur = layout(&[(1, 10), (2, 20)]);
        let want = layout(&[(1, 20), (2, 10)]);
        assert!(plan(&cur, &want, 2).is_err(), "no free slot means impossible");
    }

    #[test]
    fn untouched_items_are_never_moved() {
        let cur = layout(&[(1, 10), (2, 20), (3, 30), (4, 40)]);
        let want = layout(&[(2, 30), (3, 20)]); // only 20 and 30 move
        let moves = plan(&cur, &want, 10).unwrap();
        assert!(moves.iter().all(|m| m.item == 20 || m.item == 30));
        let end = simulate(&cur, &moves, 10).unwrap();
        assert_eq!(end[&1], 10);
        assert_eq!(end[&4], 40);
    }

    #[test]
    fn unknown_items_are_rejected() {
        let cur = layout(&[(1, 10), (2, 20)]);
        let want = layout(&[(3, 999)]); // 999 is not in the backpack
        let err = plan(&cur, &want, 50).unwrap_err().to_string();
        assert!(err.contains("not in the backpack"), "unexpected error: {err}");
    }

    #[test]
    fn out_of_range_targets_are_rejected() {
        let cur = layout(&[(1, 10)]);
        let want = layout(&[(999, 10)]);
        assert!(plan(&cur, &want, 50).is_err());
    }


    /// The UI applies a whole-bag plan; this is the size that used to crawl.
    #[test]
    fn full_bag_plan_and_simulate_are_quick() {
        let slots = 4000u32;
        let n = 3900u32; // 100 free slots, like a real bag
        let current: BTreeMap<u32, u64> = (1..=n).map(|s| (s, s as u64 + 1000)).collect();
        let mut ids: Vec<u64> = current.values().copied().collect();
        ids.sort_by_key(|id| (id.wrapping_mul(2_654_435_761)) % 1_000_003);
        let desired: BTreeMap<u32, u64> = (1..=n).map(|s| (s, ids[(s - 1) as usize])).collect();

        let t = std::time::Instant::now();
        let moves = plan(&current, &desired, slots).expect("plan");
        let end = simulate(&current, &moves, slots).expect("simulate");
        let ms = t.elapsed().as_millis();

        assert_eq!(end, desired, "planned layout must match the target");
        println!("{n} items / {slots} slots: {} moves, plan+simulate in {ms} ms", moves.len());
        assert!(ms < 3000, "plan+simulate took {ms} ms");
    }

    #[test]
    fn random_permutations_never_collide() {
        // deterministic LCG, no external crates
        let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
        let mut rnd = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as u32
        };

        for case in 0..200 {
            let n = 5 + (rnd() % 26); // 5..30 items
            let free = 1 + (rnd() % 4); // 1..4 free slots
            let slots = n + free;

            let mut slots_vec: Vec<u32> = (1..=slots).collect();
            // shuffle
            for i in (1..slots_vec.len()).rev() {
                let j = (rnd() as usize) % (i + 1);
                slots_vec.swap(i, j);
            }

            let cur: BTreeMap<u32, u64> = slots_vec
                .iter()
                .take(n as usize)
                .enumerate()
                .map(|(idx, slot)| (*slot, 1000 + idx as u64))
                .collect();

            // desired = a random permutation of the same items onto the same slots
            let mut items: Vec<u64> = cur.values().copied().collect();
            for i in (1..items.len()).rev() {
                let j = (rnd() as usize) % (i + 1);
                items.swap(i, j);
            }
            let want: BTreeMap<u32, u64> = cur
                .keys()
                .copied()
                .zip(items.iter().copied())
                .collect();

            let moves = match plan(&cur, &want, slots) {
                Ok(m) => m,
                Err(e) => panic!("case {case}: planner failed: {e}"),
            };
            let end = match simulate(&cur, &moves, slots) {
                Ok(e) => e,
                Err(e) => panic!("case {case}: plan collided: {e}"),
            };
            assert_eq!(end, want, "case {case}: wrong final layout");
        }
    }
}
