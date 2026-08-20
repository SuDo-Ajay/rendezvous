// The board's HTTP contract

use serde::{Deserialize, Serialize};

// Acknowledgement for an appended post
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppendReply {
    pub seq: u64,
    pub hash: [u8; 32],
    pub posted_at_ms: u64,
    // False when this exact post was already present
    pub was_new: bool,
}

// Head hash and length, for equivocation gossip
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HeadInfo {
    pub len: u64,
    pub head_hex: String,
    pub paillier_bits: usize,
    // When epochs begin and how long they run, in board time
    pub epoch_genesis_ms: u64,
    pub epoch_duration_ms: u64,
    // The board's clock, right now
    pub board_now_ms: u64,
}
