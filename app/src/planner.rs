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

    let mut pending: BTreeSet<u64> = target_of
        .iter()
        .filter(|(item, slot)| pos.get(item) != Some(slot))
        .map(|(item, _)| *item)
        .collect();

    let mut out = Vec::new();
    while !pending.is_empty() {
        if out.len() > 100_000 {
            bail!("planner did not converge");
        }

        // 1. an item whose target slot is free can go straight there
        let ready = pending
            .iter()
            .copied()
            .find(|item| !occupancy.contains_key(&target_of[item]));

        if let Some(item) = ready {
            let to = target_of[&item];
            let from = pos[&item];
            occupancy.remove(&from);
            occupancy.insert(to, item);
            pos.insert(item, to);
            pending.remove(&item);
            out.push(Move { item, to });
            continue;
        }

        // 2. deadlock: park one item in a free slot to break the cycle
        let free = (1..=slots).find(|s| !occupancy.contains_key(s));
        let Some(free) = free else {
            bail!("backpack is full ({slots} slots): {remaining} item(s) cannot be arranged without one empty slot",
                remaining = pending.len());
        };
        let item = *pending.iter().next().unwrap();
        let from = pos[&item];
        occupancy.remove(&from);
        occupancy.insert(free, item);
        pos.insert(item, free);
        out.push(Move { item, to: free });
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
    for (n, m) in moves.iter().enumerate() {
        let from = occ
            .iter()
            .find(|(_, item)| **item == m.item)
            .map(|(slot, _)| *slot)
            .ok_or_else(|| anyhow::anyhow!("step {n}: item {} is not in the backpack", m.item))?;
        if m.to < 1 || m.to > slots {
            bail!("step {n}: slot {} out of range", m.to);
        }
        if occ.contains_key(&m.to) {
            bail!("step {n}: move of item {} into OCCUPIED slot {}", m.item, m.to);
        }
        occ.remove(&from);
        occ.insert(m.to, m.item);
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
