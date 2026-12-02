//! Minimal typed mirrors of the TF2 GC protobuf messages we actually use.
//! Field numbers come from SteamTracking/tf2/base_gcmessages.proto and
//! tf2/gcsdk_gcmessages.proto — see PHASE1-RESEARCH.md.

#[derive(Clone, PartialEq, prost::Message)]
pub struct CMsgClientWelcome {
    #[prost(uint32, tag = "1")]
    pub version: u32,
    #[prost(bytes = "vec", tag = "2")]
    pub game_data: Vec<u8>,
    #[prost(string, tag = "3")]
    pub txn_country_code: String,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct CMsgSOCacheSubscriptionCheck {
    #[prost(fixed64, tag = "1")]
    pub owner: u64,
    #[prost(fixed64, tag = "2")]
    pub version: u64,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct CMsgSOCacheSubscriptionRefresh {
    #[prost(fixed64, tag = "1")]
    pub owner: u64,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct SubscribedType {
    #[prost(int32, tag = "1")]
    pub type_id: i32,
    #[prost(bytes = "vec", repeated, tag = "2")]
    pub object_data: Vec<Vec<u8>>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct CMsgSOCacheSubscribed {
    #[prost(fixed64, tag = "1")]
    pub owner: u64,
    #[prost(message, repeated, tag = "2")]
    pub objects: Vec<SubscribedType>,
    #[prost(fixed64, tag = "3")]
    pub version: u64,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct SingleObject {
    #[prost(int32, tag = "1")]
    pub type_id: i32,
    #[prost(bytes = "vec", tag = "2")]
    pub object_data: Vec<u8>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct CMsgSOMultipleObjects {
    #[prost(fixed64, tag = "1")]
    pub owner: u64,
    #[prost(message, repeated, tag = "2")]
    pub objects: Vec<SingleObject>,
    #[prost(fixed64, tag = "3")]
    pub version: u64,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct CMsgSOSingleObject {
    #[prost(fixed64, tag = "1")]
    pub owner: u64,
    #[prost(int32, tag = "2")]
    pub type_id: i32,
    #[prost(bytes = "vec", tag = "3")]
    pub object_data: Vec<u8>,
    #[prost(fixed64, tag = "4")]
    pub version: u64,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct CSOEconItemAttribute {
    #[prost(uint32, tag = "1")]
    pub def_index: u32,
    #[prost(uint32, tag = "2")]
    pub value: u32,
    #[prost(bytes = "vec", tag = "3")]
    pub value_bytes: Vec<u8>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct CSOEconItemEquipped {
    #[prost(uint32, tag = "1")]
    pub new_class: u32,
    #[prost(uint32, tag = "2")]
    pub new_slot: u32,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct CSOEconItem {
    #[prost(uint64, tag = "1")]
    pub id: u64,
    #[prost(uint32, tag = "2")]
    pub account_id: u32,
    #[prost(uint32, tag = "3")]
    pub inventory: u32,
    #[prost(uint32, tag = "4")]
    pub def_index: u32,
    #[prost(uint32, tag = "5")]
    pub quantity: u32,
    #[prost(uint32, tag = "6")]
    pub level: u32,
    #[prost(uint32, tag = "7")]
    pub quality: u32,
    #[prost(uint32, tag = "8")]
    pub flags: u32,
    #[prost(uint32, tag = "9")]
    pub origin: u32,
    #[prost(string, tag = "10")]
    pub custom_name: String,
    #[prost(string, tag = "11")]
    pub custom_desc: String,
    #[prost(message, repeated, tag = "12")]
    pub attribute: Vec<CSOEconItemAttribute>,
    #[prost(bool, tag = "14")]
    pub in_use: bool,
    #[prost(uint32, tag = "15")]
    pub style: u32,
    #[prost(uint64, tag = "16")]
    pub original_id: u64,
    #[prost(message, repeated, tag = "18")]
    pub equipped_state: Vec<CSOEconItemEquipped>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct CSOEconGameAccountClient {
    #[prost(uint32, tag = "1")]
    pub additional_backpack_slots: u32,
    #[prost(bool, tag = "2")]
    pub trial_account: bool,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct ItemPosition {
    #[prost(uint64, tag = "1")]
    pub item_id: u64,
    #[prost(uint32, tag = "2")]
    pub position: u32,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct CMsgSetItemPositions {
    #[prost(message, repeated, tag = "1")]
    pub item_positions: Vec<ItemPosition>,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct CMsgSortItems {
    #[prost(uint32, tag = "1")]
    pub sort_type: u32,
}

#[derive(Clone, PartialEq, prost::Message)]
pub struct CMsgUpdateItemSchema {
    #[prost(bytes = "vec", tag = "1")]
    pub items_game: Vec<u8>,
    #[prost(fixed32, tag = "2")]
    pub item_schema_version: u32,
    #[prost(string, tag = "3")]
    pub items_game_url: String,
    #[prost(bytes = "vec", tag = "4")]
    pub signature: Vec<u8>,
}
