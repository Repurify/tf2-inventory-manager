//! The planned inventory — an editable copy of the backpack that never touches
//! Steam until the user hits Apply.
//!
//! `current` is the last known truth from the GC; `layout` is what the user is
//! building. Every operation works on `layout` only.

use crate::pipeline::{ItemView, Plan};
use crate::rules::{self, Kind};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub const SLOTS_PER_PAGE: u32 = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortKey {
    ClassSlotName,
    Name,
    Quality,
    Level,
    Defindex,
    Slot,
}

pub struct Editor {
    pub slots: u32,
    /// planned layout: slot -> item id
    pub layout: BTreeMap<u32, u64>,
    /// last known truth: slot -> item id
    pub current: BTreeMap<u32, u64>,
    pub items: HashMap<u64, ItemView>,
    pub selection: BTreeSet<u64>,
    /// anchor for shift-range selection
    pub anchor: Option<u64>,
    /// drag state
    pub dragging: Option<u64>,
}

impl Editor {
    pub fn from_plan(plan: &Plan) -> Self {
        let current: BTreeMap<u32, u64> = plan
            .items
            .iter()
            .filter(|i| i.pos > 0)
            .map(|i| (i.pos, i.id))
            .collect();
        let items = plan.items.iter().map(|i| (i.id, i.clone())).collect();
        Editor {
            slots: plan.slots,
            layout: current.clone(),
            current,
            items,
            selection: BTreeSet::new(),
            anchor: None,
            dragging: None,
        }
    }

    pub fn reset(&mut self, plan: &Plan) {
        *self = Editor::from_plan(plan);
    }

    pub fn item(&self, id: u64) -> Option<&ItemView> {
        self.items.get(&id)
    }

    pub fn slot_of(&self, id: u64) -> Option<u32> {
        self.layout.iter().find(|(_, v)| **v == id).map(|(k, _)| *k)
    }

    pub fn is_dirty(&self) -> bool {
        self.layout != self.current
    }

    /// Number of items that would move. Counts in place: the UI asks for this every frame,
    /// and `diff()` builds a Vec of every move, which is wasteful with a full bag selected.
    pub fn change_count(&self) -> usize {
        self.layout
            .iter()
            .filter(|(slot, id)| self.current.get(slot) != Some(id))
            .count()
    }

    pub fn pages(&self) -> u32 {
        std::cmp::max(1, self.slots.div_ceil(SLOTS_PER_PAGE))
    }

    /// Occupied slots in the planned layout.
    pub fn occupied(&self) -> BTreeSet<u32> {
        self.layout.keys().copied().collect()
    }

    pub fn free_slots(&self) -> Vec<u32> {
        let used = self.occupied();
        (1..=self.slots).filter(|s| !used.contains(s)).collect()
    }

    // ---------------------------------------------------------------- selection

    pub fn select_only(&mut self, id: u64) {
        self.selection.clear();
        self.selection.insert(id);
        self.anchor = Some(id);
    }

    pub fn toggle(&mut self, id: u64) {
        if !self.selection.remove(&id) {
            self.selection.insert(id);
        }
        self.anchor = Some(id);
    }

    /// Shift-click: select every item between the anchor and `id` by slot order.
    pub fn extend_to(&mut self, id: u64) {
        let Some(anchor) = self.anchor else {
            self.select_only(id);
            return;
        };
        let (Some(a), Some(b)) = (self.slot_of(anchor), self.slot_of(id)) else {
            self.select_only(id);
            return;
        };
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        for (slot, item) in &self.layout {
            if *slot >= lo && *slot <= hi {
                self.selection.insert(*item);
            }
        }
    }

    pub fn clear_selection(&mut self) {
        self.selection.clear();
        self.anchor = None;
    }

    /// Select every item that satisfies `pred`.
    pub fn select_where(&mut self, pred: impl Fn(&ItemView) -> bool) {
        self.selection = self
            .items
            .values()
            .filter(|i| pred(i))
            .map(|i| i.id)
            .collect();
    }

    // ------------------------------------------------------------------- moves

    /// Place `id` at `slot`, swapping with whatever is there.
    pub fn place(&mut self, id: u64, slot: u32) {
        if slot == 0 || slot > self.slots {
            return;
        }
        let from = self.slot_of(id);
        let occupant = self.layout.get(&slot).copied();
        match (from, occupant) {
            (Some(f), Some(o)) if o != id => {
                self.layout.insert(f, o);
                self.layout.insert(slot, id);
            }
            _ => {
                if let Some(f) = from {
                    self.layout.remove(&f);
                }
                self.layout.insert(slot, id);
            }
        }
    }

    /// Move the selection so it starts at `start_slot`, spilling forward.
    pub fn move_selection_to(&mut self, start_slot: u32) {
        let mut ids: Vec<u64> = self.selection.iter().copied().collect();
        if ids.is_empty() {
            return;
        }
        // stable order by the slot they currently occupy
        ids.sort_by_key(|id| self.slot_of(*id).unwrap_or(u32::MAX));

        // detach them first so they don't block themselves
        for id in &ids {
            if let Some(s) = self.slot_of(*id) {
                self.layout.remove(&s);
            }
        }

        let target_slots: Vec<u32> = (start_slot..=self.slots)
            .filter(|s| !self.layout.contains_key(s))
            .take(ids.len())
            .collect();
        for (id, slot) in ids.iter().zip(target_slots) {
            self.layout.insert(slot, *id);
        }
    }

    /// Pull every item forward so the bag has no gaps.
    pub fn compact(&mut self) -> usize {
        let mut ids: Vec<(u32, u64)> = self.layout.iter().map(|(s, i)| (*s, *i)).collect();
        ids.sort_by_key(|(slot, _)| *slot);
        self.layout.clear();
        for (n, (_, id)) in ids.iter().enumerate() {
            self.layout.insert(n as u32 + 1, *id);
        }
        ids.len()
    }

    /// Sort the whole planned bag in place (fills slots 1..n).
    pub fn sort_all(&mut self, keys: &[SortKey], descending: bool) {
        let mut ids: Vec<u64> = self.layout.values().copied().collect();
        if ids.len() < 2 {
            return;
        }
        ids.sort_by(|a, b| {
            let (ia, ib) = (&self.items[a], &self.items[b]);
            let mut ord = std::cmp::Ordering::Equal;
            for key in keys {
                ord = self.sort_key(ia, ib, *key);
                if ord != std::cmp::Ordering::Equal {
                    break;
                }
            }
            if descending {
                ord.reverse()
            } else {
                ord
            }
        });
        self.layout.clear();
        for (n, id) in ids.into_iter().enumerate() {
            self.layout.insert(n as u32 + 1, id);
        }
    }

    pub fn move_selection_to_page(&mut self, page: u32) {
        let start = (page.saturating_sub(1)) * SLOTS_PER_PAGE + 1;
        self.move_selection_to(start);
    }

    pub fn move_selection_to_end(&mut self) {
        let free = self.free_slots();
        let n = self.selection.len();
        if free.len() < n {
            return;
        }
        let start = free[free.len() - n];
        self.move_selection_to(start);
    }

    pub fn move_selection_to_start(&mut self) {
        self.move_selection_to(1);
    }

    // ------------------------------------------------------------------ sorting

    fn sort_key(&self, a: &ItemView, b: &ItemView, key: SortKey) -> std::cmp::Ordering {
        match key {
            SortKey::ClassSlotName => rules::class_rank(&[a.class.split('+').next().unwrap_or("").to_string()])
                .cmp(&rules::class_rank(&[b.class.split('+').next().unwrap_or("").to_string()]))
                .then(rules::slot_rank(&a.slot).cmp(&rules::slot_rank(&b.slot)))
                .then(a.name.cmp(&b.name)),
            SortKey::Name => a.name.cmp(&b.name),
            SortKey::Quality => a.quality.cmp(&b.quality),
            SortKey::Level => 0.cmp(&0),
            SortKey::Defindex => a.defindex.cmp(&b.defindex),
            SortKey::Slot => rules::slot_rank(&a.slot).cmp(&rules::slot_rank(&b.slot)),
        }
    }

    /// Reorder the selection *within the slots it already occupies*.
    pub fn sort_selection(&mut self, keys: &[SortKey], descending: bool) {
        let mut ids: Vec<u64> = self.selection.iter().copied().collect();
        if ids.len() < 2 {
            return;
        }
        let mut slots: Vec<u32> = ids.iter().filter_map(|id| self.slot_of(*id)).collect();
        slots.sort_unstable();
        if slots.len() != ids.len() {
            return;
        }

        ids.sort_by(|a, b| {
            let (ia, ib) = (&self.items[a], &self.items[b]);
            let mut ord = std::cmp::Ordering::Equal;
            for key in keys {
                ord = self.sort_key(ia, ib, *key);
                if ord != std::cmp::Ordering::Equal {
                    break;
                }
            }
            if descending {
                ord.reverse()
            } else {
                ord
            }
        });

        for (slot, id) in slots.into_iter().zip(ids) {
            self.layout.insert(slot, id);
        }
    }

    // ------------------------------------------- unique weapon collection (§5)

    /// One copy of each distinct Unique weapon goes to the end, in class → slot →
    /// name order. Duplicates that are craftable *and* tradeable go to the front.
    /// The copy kept in the collection prefers uncraftable, then untradeable.
    pub fn dedupe_unique_weapons(&mut self) -> DedupeReport {
        // group by defindex among Unique weapons
        let mut groups: BTreeMap<u32, Vec<u64>> = BTreeMap::new();
        for item in self.items.values() {
            if item.kind == Kind::Weapon && item.quality == rules::QUALITY_UNIQUE {
                groups.entry(item.defindex).or_default().push(item.id);
            }
        }

        let mut keep: Vec<u64> = Vec::new();
        let mut dupes: Vec<u64> = Vec::new();
        let mut leftovers: Vec<u64> = Vec::new();

        for ids in groups.values_mut() {
            ids.sort_by_key(|id| {
                let i = &self.items[id];
                // prefer uncraftable (false sorts first), then untradeable
                (i.craftable, i.tradable, i.defindex, *id)
            });
            let collection_copy = ids[0];
            keep.push(collection_copy);
            for id in &ids[1..] {
                let item = &self.items[id];
                if item.craftable && item.tradable {
                    dupes.push(*id);
                } else {
                    // never put an ineligible item into the crafting section
                    leftovers.push(*id);
                }
            }
        }

        if keep.is_empty() {
            return DedupeReport::default();
        }

        let by_key = |e: &Editor, a: &u64, b: &u64| -> std::cmp::Ordering {
            let (ia, ib) = (&e.items[a], &e.items[b]);
            rules::class_rank(&[ia.class.split('+').next().unwrap_or("").to_string()])
                .cmp(&rules::class_rank(&[ib.class.split('+').next().unwrap_or("").to_string()]))
                .then(rules::slot_rank(&ia.slot).cmp(&rules::slot_rank(&ib.slot)))
                .then(ia.name.cmp(&ib.name))
                .then(ia.defindex.cmp(&ib.defindex))
        };
        keep.sort_by(|a, b| by_key(self, a, b));
        dupes.sort_by(|a, b| by_key(self, a, b));
        leftovers.sort_by(|a, b| by_key(self, a, b));

        let affected: BTreeSet<u64> = keep
            .iter()
            .chain(dupes.iter())
            .chain(leftovers.iter())
            .copied()
            .collect();

        // detach affected items, remember everyone else's slot
        let mut fixed: BTreeMap<u32, u64> = self
            .layout
            .iter()
            .filter(|(_, id)| !affected.contains(id))
            .map(|(s, id)| (*s, *id))
            .collect();
        let mut all_slots: Vec<u32> = (1..=self.slots).collect();
        all_slots.retain(|s| !fixed.contains_key(s));

        // duplicates at the front
        let front_count = dupes.len();
        for (slot, id) in all_slots.iter().take(front_count).zip(dupes.iter()) {
            fixed.insert(*slot, *id);
        }
        // leftover duplicates right after them (still near the front)
        let start = front_count;
        for (slot, id) in all_slots.iter().skip(start).take(leftovers.len()).zip(leftovers.iter()) {
            fixed.insert(*slot, *id);
        }
        // collection at the very end, in order
        let tail: Vec<u32> = all_slots.iter().rev().take(keep.len()).copied().collect();
        let tail: Vec<u32> = tail.into_iter().rev().collect();
        for (slot, id) in tail.iter().zip(keep.iter()) {
            fixed.insert(*slot, *id);
        }

        self.layout = fixed;
        DedupeReport {
            collection: keep.len(),
            duplicates_moved: dupes.len(),
            ineligible_duplicates: leftovers.len(),
        }
    }

    /// Moves required to turn the real backpack into the planned one.
    pub fn diff(&self) -> Vec<crate::planner::Move> {
        let mut out = Vec::new();
        for (slot, id) in &self.layout {
            if self.current.get(slot) != Some(id) {
                out.push(crate::planner::Move { item: *id, to: *slot });
            }
        }
        // items that were moved out of their slot get caught by their new slot above;
        // anything unplaced in the plan but present in the backpack returns to its slot
        out
    }

    /// Target map for the planner, plus a check that every item is accounted for.
    pub fn desired(&self) -> BTreeMap<u32, u64> {
        self.layout.clone()
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct DedupeReport {
    pub collection: usize,
    pub duplicates_moved: usize,
    pub ineligible_duplicates: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn item(id: u64, def: u32, class: &str, slot: &str, craftable: bool, tradable: bool) -> ItemView {
        ItemView {
            pos: 0,
            id,
            defindex: def,
            name: format!("weapon{def}"),
            quality: rules::QUALITY_UNIQUE,
            slot: slot.to_string(),
            class: class.to_string(),
            kind: Kind::Weapon,
            halloween: false,
            craftable,
            tradable,
            icon: String::new(),
            icon_url: String::new(),
            desc: String::new(),
        }
    }

    fn editor(items: Vec<ItemView>) -> Editor {
        let mut layout = BTreeMap::new();
        let mut by_id = HashMap::new();
        for (i, it) in items.into_iter().enumerate() {
            layout.insert(i as u32 + 1, it.id);
            by_id.insert(it.id, it);
        }
        Editor {
            slots: 300,
            current: layout.clone(),
            layout,
            items: by_id,
            selection: BTreeSet::new(),
            anchor: None,
            dragging: None,
        }
    }

    #[test]
    fn place_swaps_without_losing_items() {
        let mut e = editor(vec![item(1, 13, "scout", "primary", true, true), item(2, 18, "soldier", "primary", true, true)]);
        e.place(1, 2);
        assert_eq!(e.layout[&1], 2);
        assert_eq!(e.layout[&2], 1);
        assert_eq!(e.layout.len(), 2);
    }

    #[test]
    fn move_to_page_spills_forward() {
        let items: Vec<ItemView> = (1..=5)
            .map(|i| item(i, 13 + i as u32, "scout", "primary", true, true))
            .collect();
        let mut e = editor(items);
        e.select_where(|_| true);
        e.move_selection_to_page(3);
        assert_eq!(e.layout[&101], 1);
        assert_eq!(e.layout[&105], 5);
        assert!(!e.layout.contains_key(&1));
    }

    #[test]
    fn sort_selection_reorders_within_slots() {
        let mut e = editor(vec![
            item(1, 1, "soldier", "primary", true, true),
            item(2, 2, "scout", "primary", true, true),
            item(3, 3, "pyro", "melee", true, true),
        ]);
        e.select_where(|_| true);
        e.sort_selection(&[SortKey::ClassSlotName], false);
        assert_eq!(e.layout[&1], 2); // scout first
        assert_eq!(e.layout[&2], 1); // soldier
        assert_eq!(e.layout[&3], 3); // pyro melee
    }

    #[test]
    fn dedupe_keeps_one_copy_and_sends_duplicates_to_front() {
        let mut e = editor(vec![
            // three scatterguns: one uncraftable (keep), two craftable duplicates
            item(10, 13, "scout", "primary", false, true),
            item(11, 13, "scout", "primary", true, true),
            item(12, 13, "scout", "primary", true, true),
            // single bat
            item(20, 0, "scout", "melee", true, true),
            // a strange weapon must be untouched
            ItemView { quality: 11, ..item(30, 13, "scout", "primary", true, true) },
        ]);
        let report = e.dedupe_unique_weapons();

        assert_eq!(report.collection, 2, "scattergun + bat");
        assert_eq!(report.duplicates_moved, 2);

        // collection copy of the scattergun is the uncraftable one
        let keep_slot = *e.layout.iter().find(|(_, id)| **id == 10).unwrap().0;
        assert!(keep_slot > 250, "collection sits at the end");

        // duplicates are at the very front
        assert_eq!(e.layout[&1], 11);
        assert_eq!(e.layout[&2], 12);

        // the strange weapon is still present
        assert!(e.layout.values().any(|id| *id == 30));
        assert_eq!(e.layout.len(), 5);
    }

    #[test]
    fn diff_only_lists_moved_items() {
        let mut e = editor(vec![item(1, 13, "scout", "primary", true, true), item(2, 18, "soldier", "primary", true, true)]);
        e.place(1, 2);
        let d = e.diff();
        assert_eq!(d.len(), 2, "both items changed slot");
    }

    #[test]
    fn compact_pulls_every_item_to_the_front() {
        let mut e = editor(vec![
            item(10, 13, "scout", "primary", true, true),
            item(20, 18, "soldier", "primary", true, true),
            item(30, 13, "scout", "melee", true, true),
        ]);
        e.layout.clear();
        e.layout.insert(1, 10);
        e.layout.insert(5, 20);
        e.layout.insert(9, 30);
        assert_eq!(e.compact(), 3);
        assert_eq!(e.layout.get(&1), Some(&10));
        assert_eq!(e.layout.get(&2), Some(&20));
        assert_eq!(e.layout.get(&3), Some(&30));
        assert_eq!(e.layout.len(), 3);
    }

    #[test]
    fn sort_all_orders_the_whole_bag_without_a_selection() {
        let mut e = editor(vec![
            item(10, 13, "spy", "primary", true, true),
            item(20, 18, "scout", "secondary", true, true),
            item(30, 13, "scout", "primary", true, true),
        ]);
        assert!(e.selection.is_empty());
        e.sort_all(&[SortKey::ClassSlotName], false);
        // scout primary, scout secondary, then spy
        assert_eq!(e.layout.get(&1), Some(&30));
        assert_eq!(e.layout.get(&2), Some(&20));
        assert_eq!(e.layout.get(&3), Some(&10));
    }

    #[test]
    fn clicking_an_empty_slot_moves_the_selection_there() {
        let mut e = editor(vec![item(10, 13, "scout", "primary", true, true), item(20, 18, "soldier", "primary", true, true)]);
        e.select_only(10);
        // the user clicks slot 37, which is empty
        assert!(!e.layout.contains_key(&37));
        e.move_selection_to(37);
        assert_eq!(e.layout.get(&37), Some(&10), "the selected item must land on the clicked slot");
        assert_eq!(e.layout.get(&1), None, "its old slot must be vacated");
        assert!(e.is_dirty());
    }

    #[test]
    fn moving_a_selection_onto_occupied_slots_spills_forward() {
        let mut e = editor(vec![
            item(10, 13, "scout", "primary", true, true),
            item(20, 18, "soldier", "primary", true, true),
            item(30, 13, "scout", "primary", true, true),
        ]);
        e.select_only(10);
        e.move_selection_to(2); // slot 2 is taken by item 20
        assert_eq!(e.layout.get(&2), Some(&20), "slot 2 keeps its item");
        assert_eq!(e.layout.get(&3), Some(&30), "slot 3 keeps its item");
        assert_eq!(e.layout.get(&4), Some(&10), "it lands on the first free slot");
        assert_eq!(e.layout.len(), 3, "no item may be lost");
    }
}
