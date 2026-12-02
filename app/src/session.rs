//! GC session on top of the local bridge: welcome, SO cache, moves, refresh.

use crate::gc::{Bridge, GcMessage, PROTO_MASK};
use crate::inventory::{position_to_token, Inventory, Item};
use crate::planner::Move;
use crate::proto::*;
use anyhow::{bail, Result};
use prost::Message;
use std::time::{Duration, Instant};

pub const EGC_SET_ITEM_POSITION: u32 = 1001;
pub const EGC_SET_ITEM_POSITIONS: u32 = 1100;
pub const EGC_CLIENT_WELCOME: u32 = 4004;
pub const EGC_CLIENT_GOODBYE: u32 = 4008;
pub const EGC_UPDATE_ITEM_SCHEMA: u32 = 1049;
pub const EGC_SORT_ITEMS: u32 = 1041;

pub const ESO_CREATE: u32 = 21;
pub const ESO_UPDATE: u32 = 22;
pub const ESO_DESTROY: u32 = 23;
pub const ESO_CACHE_SUBSCRIBED: u32 = 24;
pub const ESO_UPDATE_MULTIPLE: u32 = 26;
pub const ESO_CACHE_SUBSCRIPTION_CHECK: u32 = 27;
pub const ESO_CACHE_SUBSCRIPTION_REFRESH: u32 = 28;

pub struct Session {
    pub bridge: Bridge,
    pub inv: Inventory,
    pub version: u32,
    pub schema_url: Option<String>,
    pub saw_cache: bool,
}

impl Session {
    /// Attach to the running Steam client and wait for the GC to welcome us.
    ///
    /// The GC rate-limits logons when a client reconnects quickly, so keep asking
    /// for a couple of minutes instead of failing on the first 20s.
    pub fn open(dll: &str) -> Result<Self> {
        let bridge = Bridge::attach(dll, 440)?;
        eprintln!("[gc] transport: {}", bridge.transport);
        let mut session = Session {
            bridge,
            inv: Inventory::default(),
            version: 0,
            schema_url: None,
            saw_cache: false,
        };
        let deadline = Instant::now() + Duration::from_secs(180);
        loop {
            match session.wait_for_welcome(Duration::from_secs(20)) {
                Ok(()) => return Ok(session),
                Err(e) if Instant::now() < deadline => {
                    eprintln!("[gc] no welcome yet ({e}) — retrying");
                    std::thread::sleep(Duration::from_secs(6));
                }
                Err(e) => {
                    anyhow::bail!(
                        "the GC never welcomed us ({e}). Check Steam is running and logged in, \
                         and that Team Fortress 2 is closed"
                    )
                }
            }
        }
    }

    fn next_message(&self, deadline: Instant) -> Result<GcMessage> {
        let now = Instant::now();
        if now >= deadline {
            bail!("timed out waiting for GC message");
        }
        self.bridge
            .pump_for(deadline - now)
            .ok_or_else(|| anyhow::anyhow!("timed out waiting for GC message"))
    }

    fn wait_for_welcome(&mut self, timeout: Duration) -> Result<()> {
        let deadline = Instant::now() + timeout;
        loop {
            let msg = self.next_message(deadline)?;
            let is_welcome = msg.type_id == EGC_CLIENT_WELCOME;
            self.handle(msg)?;
            if is_welcome {
                return Ok(());
            }
        }
    }

    /// Pull the whole backpack, waiting for a fresh CacheSubscribed.
    /// Re-asks the GC if nothing arrives — a lost refresh request is common enough
    /// that a single ask is not reliable.
    pub fn load_backpack(&mut self, timeout: Duration) -> Result<()> {
        if self.saw_cache {
            return Ok(());
        }
        self.pump_until_cache(timeout)
    }

    fn pump_until_cache(&mut self, timeout: Duration) -> Result<()> {
        let deadline = Instant::now() + timeout;
        let mut next_nudge = Instant::now() + Duration::from_secs(6);
        loop {
            if Instant::now() >= deadline {
                bail!("timed out waiting for the SO cache from the GC");
            }
            if Instant::now() >= next_nudge {
                let _ = self.request_refresh();
                next_nudge = Instant::now() + Duration::from_secs(6);
            }
            if let Some(msg) = self.bridge.pump_for(Duration::from_millis(200)) {
                self.handle(msg)?;
                if self.saw_cache {
                    return Ok(());
                }
            }
        }
    }

    /// Apply one GC message to local state.
    fn handle(&mut self, msg: GcMessage) -> Result<()> {
        if std::env::var_os("TF2SORTER_DEBUG").is_some() {
            eprintln!(
                "[gc] <- type {} ({} bytes, protobuf {})",
                msg.type_id,
                msg.payload.len(),
                msg.protobuf
            );
        }
        match msg.type_id {
            EGC_CLIENT_WELCOME => {
                let welcome = CMsgClientWelcome::decode(msg.payload.as_slice())?;
                self.version = welcome.version;
                Ok(())
            }
            EGC_CLIENT_GOODBYE => bail!("GC closed the session"),
            EGC_UPDATE_ITEM_SCHEMA => {
                if let Ok(schema) = CMsgUpdateItemSchema::decode(msg.payload.as_slice()) {
                    self.schema_url = Some(schema.items_game_url);
                }
                Ok(())
            }
            ESO_CACHE_SUBSCRIPTION_CHECK => {
                let check = CMsgSOCacheSubscriptionCheck::decode(msg.payload.as_slice())?;
                if self.inv.steam_id == 0 && check.owner != 0 {
                    self.inv.steam_id = check.owner;
                }
                self.request_refresh()?;
                Ok(())
            }
            ESO_CACHE_SUBSCRIBED => {
                self.inv.load_subscribed(&msg.payload)?;
                self.saw_cache = true;
                Ok(())
            }
            ESO_UPDATE_MULTIPLE => {
                self.inv.apply_multiple(&msg.payload)?;
                Ok(())
            }
            ESO_UPDATE | ESO_CREATE | ESO_DESTROY => {
                if let Ok(update) = CMsgSOSingleObject::decode(msg.payload.as_slice()) {
                    self.inv.apply_object(update.type_id, &update.object_data);
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    pub fn request_refresh(&self) -> Result<()> {
        if self.inv.steam_id == 0 {
            return Ok(());
        }
        self.bridge.send_proto(
            ESO_CACHE_SUBSCRIPTION_REFRESH,
            &CMsgSOCacheSubscriptionRefresh { owner: self.inv.steam_id },
        )
    }

    /// Ask for a fresh cache and apply it. This is the only trustworthy verification.
    pub fn refresh(&mut self, timeout: Duration) -> Result<()> {
        self.saw_cache = false;
        self.request_refresh()?;
        self.pump_until_cache(timeout)
    }

    /// Single position move (k_EMsgGCSetItemPosition, legacy 16-byte body).
    pub fn move_one(&self, item: u64, position: u32) -> Result<()> {
        let token = position_to_token(position);
        let mut body = Vec::with_capacity(16);
        body.extend_from_slice(&item.to_le_bytes());
        body.extend_from_slice(&token.to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        self.bridge.send_legacy(EGC_SET_ITEM_POSITION, &body)
    }

    /// Server-side sort (k_EMsgGCSortItems). This is all TF2Autobot does for
    /// inventory ordering — it has no custom positioning at all.
    pub fn sort_backpack(&self, sort_type: u32) -> Result<()> {
        self.bridge.send_proto(EGC_SORT_ITEMS, &CMsgSortItems { sort_type })
    }

    /// Batched position move (k_EMsgGCSetItemPositions, protobuf).
    pub fn move_many(&self, moves: &[Move]) -> Result<()> {
        let req = CMsgSetItemPositions {
            item_positions: moves
                .iter()
                .map(|m| ItemPosition {
                    item_id: m.item,
                    position: position_to_token(m.to),
                })
                .collect(),
        };
        self.bridge.send_proto(EGC_SET_ITEM_POSITIONS, &req)
    }

    pub fn item(&self, id: u64) -> Option<&Item> {
        self.inv.find(id)
    }

    /// Drain updates for a while so the local model catches up (best effort).
    pub fn settle(&mut self, quiet: Duration, max: Duration) {
        let start = Instant::now();
        let mut last = Instant::now();
        while start.elapsed() < max {
            match self.bridge.pump_for(Duration::from_millis(50)) {
                Some(msg) => {
                    let _ = self.handle(msg);
                    last = Instant::now();
                }
                None => {
                    if last.elapsed() >= quiet {
                        break;
                    }
                }
            }
        }
    }
}

/// Message types that carry protobuf payloads.
#[allow(dead_code)]
pub fn is_proto_type(type_id: u32) -> bool {
    type_id & PROTO_MASK != 0
}
