use serde::{Deserialize, Serialize};
use std::fmt;

const CTX_USER_ID: &str = "matchmaking.v1 user-id";
const CTX_PAIR_ID: &str = "matchmaking.v1 pair-id";
const CTX_PAIR_SEED: &str = "matchmaking.v1 pair-signing-seed";
const CTX_REPLY_SEED: &str = "matchmaking.v1 pair-reply-seed";

// Handle for a registered user
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct UserId(pub [u8; 32]);

impl UserId {
    pub fn from_verifying_key(vk_bytes: &[u8; 32]) -> UserId {
        UserId(blake3::derive_key(CTX_USER_ID, vk_bytes))
    }
}

// Epoch counter
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub struct Epoch(pub u64);

// Position within a committee
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub struct MemberIdx(pub u8);

impl MemberIdx {
    pub fn as_usize(self) -> usize {
        self.0 as usize
    }
}

// Enum to declare which input of the multiplication an user offers
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Role {
    // 'x' reference like
    X,
    // 'y' reference like
    Y,
}

impl Role {
    pub fn for_pair(me: &UserId, peer: &UserId) -> Role {
        assert_ne!(me, peer, "cannot pair a user with themselves");
        if me < peer {
            Role::X
        } else {
            Role::Y
        }
    }

    pub fn opposite(self) -> Role {
        match self {
            Role::X => Role::Y,
            Role::Y => Role::X,
        }
    }
}

// Scopre of pair identifier - Persistent for testing purposes, supposed to be different for each epoch
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum PairScope {
    Epoch(Epoch),
    Persistent,
}

impl PairScope {
    fn tag(self) -> [u8; 9] {
        let mut out = [0u8; 9];
        match self {
            PairScope::Persistent => out[0] = 0,
            PairScope::Epoch(Epoch(t)) => {
                out[0] = 1;
                out[1..].copy_from_slice(&t.to_le_bytes());
            }
        }
        out
    }
}

// Identifier for one ordered-by-User Id pair of users
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PairId(pub [u8; 32]);

impl PairId {
    pub fn derive(shared: &[u8; 32], a: &UserId, b: &UserId, scope: PairScope) -> PairId {
        assert_ne!(a, b, "cannot pair a user with themselves");

        let (lo, hi) = if a < b { (a, b) } else { (b, a) };
        let mut h = blake3::Hasher::new_derive_key(CTX_PAIR_ID);

        h.update(shared);
        h.update(&lo.0);
        h.update(&hi.0);
        h.update(&scope.tag());

        PairId(*h.finalize().as_bytes())
    }

    pub fn pseudonym_seed(&self, my_signing_secret: &[u8; 32], role: Role) -> [u8; 32] {
        let mut h = blake3::Hasher::new_derive_key(CTX_PAIR_SEED);

        h.update(my_signing_secret);
        h.update(&self.0);
        h.update(&[match role {
            Role::X => 0u8,
            Role::Y => 1u8,
        }]);

        *h.finalize().as_bytes()
    }

    pub fn reply_seed(&self, my_signing_secret: &[u8; 32], role: Role) -> [u8; 32] {
        let mut h = blake3::Hasher::new_derive_key(CTX_REPLY_SEED);
        h.update(my_signing_secret);
        h.update(&self.0);
        h.update(&[match role {
            Role::X => 0u8,
            Role::Y => 1u8,
        }]);
        *h.finalize().as_bytes()
    }
}

macro_rules! hex_debug {
    ($t:ty, $label:literal) => {
        impl fmt::Display for $t {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", hex::encode(&self.0[..6]))
            }
        }
        impl fmt::Debug for $t {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", $label, hex::encode(&self.0[..6]))
            }
        }
    };
}

hex_debug!(UserId, "UserId");
hex_debug!(PairId, "PairId");

#[cfg(test)]
mod tests {
    use super::*;

    fn uid(b: u8) -> UserId {
        UserId([b; 32])
    }

    #[test]
    fn pair_id_is_symmetric() {
        let s = [7u8; 32];
        let (a, b) = (uid(1), uid(2));

        assert_eq!(
            PairId::derive(&s, &a, &b, PairScope::Persistent),
            PairId::derive(&s, &b, &a, PairScope::Persistent),
            "Alice and Bob must land on the same rendezvous point"
        );
    }

    #[test]
    fn pair_id_needs_the_shared_secret() {
        let (a, b) = (uid(1), uid(2));

        // An observer who knows both UserIds but guesses the secret gets nothing
        assert_ne!(
            PairId::derive(&[7u8; 32], &a, &b, PairScope::Persistent),
            PairId::derive(&[8u8; 32], &a, &b, PairScope::Persistent)
        );
    }

    #[test]
    fn scope_separates_ids() {
        let s = [7u8; 32];
        let (a, b) = (uid(1), uid(2));
        let persistent = PairId::derive(&s, &a, &b, PairScope::Persistent);
        let e1 = PairId::derive(&s, &a, &b, PairScope::Epoch(Epoch(1)));
        let e2 = PairId::derive(&s, &a, &b, PairScope::Epoch(Epoch(2)));

        assert_ne!(persistent, e1);
        assert_ne!(e1, e2);
    }

    #[test]
    fn roles_are_opposite_and_agreed() {
        let (a, b) = (uid(1), uid(2));
        let ra = Role::for_pair(&a, &b);
        let rb = Role::for_pair(&b, &a);

        assert_eq!(ra, rb.opposite());
        assert_eq!(ra, Role::for_pair(&a, &b));
    }

    #[test]
    fn pseudonyms_differ_between_the_two_parties() {
        let s = [7u8; 32];
        let (a, b) = (uid(1), uid(2));
        let pid = PairId::derive(&s, &a, &b, PairScope::Persistent);
        let alice_seed = pid.pseudonym_seed(&[0xAA; 32], Role::X);
        let bob_seed = pid.pseudonym_seed(&[0xBB; 32], Role::Y);

        assert_ne!(alice_seed, bob_seed);
        assert_eq!(alice_seed, pid.pseudonym_seed(&[0xAA; 32], Role::X));
    }

    #[test]
    fn pseudonyms_are_unlinkable_across_pairs() {
        let (a, b, c) = (uid(1), uid(2), uid(3));
        let sk = [0xAA; 32];
        let p_ab = PairId::derive(&[7u8; 32], &a, &b, PairScope::Persistent);
        let p_ac = PairId::derive(&[9u8; 32], &a, &c, PairScope::Persistent);

        assert_ne!(
            p_ab.pseudonym_seed(&sk, Role::X),
            p_ac.pseudonym_seed(&sk, Role::X),
            "same user must not reuse a pseudonym across pairs"
        );
    }

    #[test]
    fn reply_key_is_recoverable_and_independent_of_the_pseudonym() {
        let pid = PairId::derive(&[7u8; 32], &uid(1), &uid(2), PairScope::Persistent);
        let sk = [0xAA; 32];

        assert_eq!(pid.reply_seed(&sk, Role::X), pid.reply_seed(&sk, Role::X));
        assert_ne!(
            pid.reply_seed(&sk, Role::X),
            pid.pseudonym_seed(&sk, Role::X)
        );
        assert_ne!(pid.reply_seed(&sk, Role::X), pid.reply_seed(&sk, Role::Y));
    }

    #[test]
    fn domain_separation_holds() {
        // A pair id must never be usable as a pseudonym seed and vice versa
        let s = [7u8; 32];
        let (a, b) = (uid(1), uid(2));
        let pid = PairId::derive(&s, &a, &b, PairScope::Persistent);

        assert_ne!(pid.0, pid.pseudonym_seed(&s, Role::X));
    }

    #[test]
    fn ids_round_trip_through_postcard() {
        let v = (
            uid(3),
            Epoch(9),
            MemberIdx(2),
            Role::Y,
            PairScope::Epoch(Epoch(4)),
            PairId([5u8; 32]),
        );
        let bytes = postcard::to_allocvec(&v).unwrap();
        let back: (UserId, Epoch, MemberIdx, Role, PairScope, PairId) =
            postcard::from_bytes(&bytes).unwrap();

        assert_eq!(v, back);
    }
}
