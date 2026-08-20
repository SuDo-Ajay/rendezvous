use crate::ids::PairId;
use crate::payload::{MalformedPost, Payload, PROTOCOL_VERSION};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const CTX_SIGNATURE: &str = "matchmaking.v1 post-signature";
const CTX_CHAIN: &str = "matchmaking.v1 board-chain";
const CTX_CONTENT: &str = "matchmaking.v1 post-content";

// Deduplication key for a post. Hash of (version, author, payloard)
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PostId(pub [u8; 32]);

// A link in the board's chain
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChainHash(pub [u8; 32]);

impl ChainHash {
    // The empty chain's head
    pub fn genesis() -> ChainHash {
        ChainHash(blake3::derive_key(CTX_CHAIN, b"genesis"))
    }
}

macro_rules! hex_debug {
    ($t:ty, $label:literal) => {
        impl std::fmt::Debug for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "{}({})", $label, hex::encode(&self.0[..6]))
            }
        }
        impl std::fmt::Display for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "{}", hex::encode(&self.0[..6]))
            }
        }
    };
}
hex_debug!(PostId, "PostId");
hex_debug!(ChainHash, "ChainHash");

// A payload and they key that authored it and a signature over both
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedPost {
    pub version: u16,
    pub author: [u8; 32],
    pub payload: Payload,
    #[serde(with = "serde_sig")]
    pub sig: [u8; 64],
}

// The exact bytes an author signs
fn signing_digest(version: u16, author: &[u8; 32], payload: &Payload) -> PostId {
    let body = postcard::to_allocvec(&(version, author, payload))
        .expect("payload serialisation is infallible");
    let mut h = blake3::Hasher::new_derive_key(CTX_SIGNATURE);
    h.update(&body);
    PostId(*h.finalize().as_bytes())
}

impl SignedPost {
    pub fn sign(sk: &SigningKey, payload: Payload) -> SignedPost {
        let author = sk.verifying_key().to_bytes();
        let digest = signing_digest(PROTOCOL_VERSION, &author, &payload);
        let sig = sk.sign(&digest.0).to_bytes();

        SignedPost {
            version: PROTOCOL_VERSION,
            author,
            payload,
            sig,
        }
    }

    pub fn id(&self) -> PostId {
        signing_digest(self.version, &self.author, &self.payload)
    }

    // Hash over everything including the signature
    pub fn content_hash(&self) -> [u8; 32] {
        let body = postcard::to_allocvec(self).expect("serialisation is infallible");
        let mut h = blake3::Hasher::new_derive_key(CTX_CONTENT);
        h.update(&body);
        *h.finalize().as_bytes()
    }

    pub fn verify(&self) -> Result<(), VerifyError> {
        if self.version != PROTOCOL_VERSION {
            return Err(VerifyError::WrongVersion {
                expected: PROTOCOL_VERSION,
                found: self.version,
            });
        }
        let vk = VerifyingKey::from_bytes(&self.author).map_err(|_| VerifyError::BadAuthorKey)?;
        let sig = Signature::from_bytes(&self.sig);

        vk.verify_strict(&self.id().0, &sig)
            .map_err(|_| VerifyError::BadSignature)
    }

    pub fn pair_id(&self) -> Option<PairId> {
        self.payload.pair_id()
    }
}

impl std::fmt::Debug for SignedPost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "SignedPost{{ {:?} by {} }}",
            self.payload.kind(),
            hex::encode(&self.author[..6])
        )
    }
}

mod serde_sig {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &[u8; 64], s: S) -> Result<S::Ok, S::Error> {
        let (a, b): (&[u8; 32], &[u8; 32]) =
            (v[..32].try_into().unwrap(), v[32..].try_into().unwrap());

        serde::Serialize::serialize(&(a, b), s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 64], D::Error> {
        let (a, b): ([u8; 32], [u8; 32]) = Deserialize::deserialize(d)?;
        let mut out = [0u8; 64];
        out[..32].copy_from_slice(&a);
        out[32..].copy_from_slice(&b);

        Ok(out)
    }
}

// A signed post as the board committed to it
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct BoardRecord {
    pub seq: u64,
    pub posted_at_ms: u64,
    pub prev_hash: ChainHash,
    pub hash: ChainHash,
    pub post: SignedPost,
}

fn chain_hash(seq: u64, prev: &ChainHash, posted_at_ms: u64, content: &[u8; 32]) -> ChainHash {
    let mut h = blake3::Hasher::new_derive_key(CTX_CHAIN);

    h.update(&seq.to_le_bytes());
    h.update(&prev.0);
    h.update(&posted_at_ms.to_le_bytes());
    h.update(content);

    ChainHash(*h.finalize().as_bytes())
}

impl BoardRecord {
    pub fn append(prev: &ChainHash, seq: u64, posted_at_ms: u64, post: SignedPost) -> BoardRecord {
        let hash = chain_hash(seq, prev, posted_at_ms, &post.content_hash());
        BoardRecord {
            seq,
            posted_at_ms,
            prev_hash: *prev,
            hash,
            post,
        }
    }

    pub fn recomputed_hash(&self) -> ChainHash {
        chain_hash(
            self.seq,
            &self.prev_hash,
            self.posted_at_ms,
            &self.post.content_hash(),
        )
    }
}

// Streaming verifier for a client following the board
pub struct ChainVerifier {
    head: ChainHash,
    next_seq: u64,
    seen: HashSet<PostId>,
    paillier_bytes: usize,
}

// Outcome of accepting a record
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Accepted {
    // New content
    New,
    // Content already seen at an earlier sequence number
    Duplicate,
}

impl ChainVerifier {
    pub fn new(paillier_bytes: usize) -> ChainVerifier {
        ChainVerifier {
            head: ChainHash::genesis(),
            next_seq: 0,
            seen: HashSet::new(),
            paillier_bytes,
        }
    }

    // Resume from a checkpoint this client established itself
    pub fn resume(next_seq: u64, head: ChainHash, paillier_bytes: usize) -> ChainVerifier {
        ChainVerifier {
            head,
            next_seq,
            seen: HashSet::new(),
            paillier_bytes,
        }
    }

    pub fn head(&self) -> ChainHash {
        self.head
    }

    pub fn next_seq(&self) -> u64 {
        self.next_seq
    }

    pub fn accept(&mut self, rec: &BoardRecord) -> Result<Accepted, VerifyError> {
        if rec.seq != self.next_seq {
            return Err(VerifyError::SeqGap {
                expected: self.next_seq,
                found: rec.seq,
            });
        }

        if rec.prev_hash != self.head {
            return Err(VerifyError::ChainBroken { at_seq: rec.seq });
        }

        if rec.recomputed_hash() != rec.hash {
            return Err(VerifyError::BadRecordHash { at_seq: rec.seq });
        }

        rec.post.verify()?;
        rec.post.payload.well_formed(self.paillier_bytes)?;

        self.head = rec.hash;
        self.next_seq += 1;

        if self.seen.insert(rec.post.id()) {
            Ok(Accepted::New)
        } else {
            Ok(Accepted::Duplicate)
        }
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum VerifyError {
    #[error("protocol version mismatch: expected {expected}, found {found}")]
    WrongVersion { expected: u16, found: u16 },
    #[error("author key is not a valid Ed25519 point")]
    BadAuthorKey,
    #[error("signature does not verify against the declared author")]
    BadSignature,
    #[error("sequence gap: expected {expected}, found {found}")]
    SeqGap { expected: u64, found: u64 },
    #[error("chain broken at seq {at_seq}: prev_hash does not match our head")]
    ChainBroken { at_seq: u64 },
    #[error("record hash at seq {at_seq} does not match its contents")]
    BadRecordHash { at_seq: u64 },
    #[error(transparent)]
    Malformed(#[from] MalformedPost),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{Epoch, MemberIdx, PairScope, Role, UserId};
    use crate::payload::*;

    const PB: usize = 384;

    fn key(b: u8) -> SigningKey {
        SigningKey::from_bytes(&[b; 32])
    }

    fn pid() -> PairId {
        PairId::derive(
            &[7u8; 32],
            &UserId([1u8; 32]),
            &UserId([2u8; 32]),
            PairScope::Persistent,
        )
    }

    fn sealed() -> SealedBox {
        SealedBox {
            enc: [9u8; 32],
            ct: vec![0u8; SealedBox::SEALED_SCALAR_CT_LEN],
        }
    }

    fn like(role: Role) -> Payload {
        Payload::LikeSubmission(LikeSubmission {
            epoch: Epoch(1),
            pair_id: pid(),
            role,
            shares: (0..COMMITTEE_SIZE).map(|_| sealed()).collect(),
            reply_pk: [4u8; 32],
        })
    }

    fn match_share(m: u8) -> Payload {
        Payload::MatchShare(MatchShare {
            epoch: Epoch(1),
            pair_id: pid(),
            member: MemberIdx(m),
            sealed_for_x: sealed(),
            sealed_for_y: sealed(),
        })
    }

    fn chain(posts: Vec<SignedPost>) -> Vec<BoardRecord> {
        let mut head = ChainHash::genesis();
        let mut out = Vec::new();
        for (i, p) in posts.into_iter().enumerate() {
            let rec = BoardRecord::append(&head, i as u64, 1_700_000_000_000 + i as u64, p);
            head = rec.hash;
            out.push(rec);
        }

        out
    }

    #[test]
    fn sign_and_verify() {
        let p = SignedPost::sign(&key(1), like(Role::X));
        p.verify().unwrap();

        assert_eq!(p.author, key(1).verifying_key().to_bytes());
    }

    #[test]
    fn tampered_payload_fails() {
        let mut p = SignedPost::sign(&key(1), like(Role::X));
        if let Payload::LikeSubmission(ref mut l) = p.payload {
            l.role = Role::Y;
        }

        assert_eq!(p.verify(), Err(VerifyError::BadSignature));
    }

    #[test]
    fn tampered_author_fails() {
        let mut p = SignedPost::sign(&key(1), like(Role::X));
        p.author = key(2).verifying_key().to_bytes();

        assert_eq!(p.verify(), Err(VerifyError::BadSignature));
    }

    #[test]
    fn version_is_bound_into_the_signature() {
        let mut p = SignedPost::sign(&key(1), like(Role::X));
        p.version = PROTOCOL_VERSION + 1;

        assert!(matches!(p.verify(), Err(VerifyError::WrongVersion { .. })));
    }

    #[test]
    fn nonsense_author_key_is_rejected_not_panicked() {
        let mut p = SignedPost::sign(&key(1), like(Role::X));
        p.author = [0xFF; 32];

        assert!(matches!(
            p.verify(),
            Err(VerifyError::BadAuthorKey) | Err(VerifyError::BadSignature)
        ));
    }

    #[test]
    fn post_id_ignores_the_signature_but_not_the_content() {
        let a = SignedPost::sign(&key(1), like(Role::X));
        let b = SignedPost::sign(&key(1), like(Role::X));

        assert_eq!(a.id(), b.id(), "same author, same payload, same id");
        let c = SignedPost::sign(&key(2), like(Role::X));

        assert_ne!(a.id(), c.id(), "different author must give a different id");
        let d = SignedPost::sign(&key(1), like(Role::Y));

        assert_ne!(a.id(), d.id(), "different payload must give a different id");
    }

    #[test]
    fn signed_post_round_trips() {
        let p = SignedPost::sign(&key(3), match_share(1));
        let bytes = postcard::to_allocvec(&p).unwrap();
        let back: SignedPost = postcard::from_bytes(&bytes).unwrap();

        assert_eq!(p, back);
        back.verify().unwrap();
    }

    #[test]
    fn a_clean_chain_verifies() {
        let recs = chain(vec![
            SignedPost::sign(&key(1), like(Role::X)),
            SignedPost::sign(&key(2), like(Role::Y)),
            SignedPost::sign(&key(3), match_share(0)),
        ]);
        let mut v = ChainVerifier::new(PB);
        for r in &recs {
            assert_eq!(v.accept(r).unwrap(), Accepted::New);
        }

        assert_eq!(v.next_seq(), 3);
        assert_eq!(v.head(), recs.last().unwrap().hash);
    }

    #[test]
    fn a_resumed_verifier_continues_an_existing_chain() {
        let recs = chain(vec![
            SignedPost::sign(&key(1), like(Role::X)),
            SignedPost::sign(&key(2), like(Role::Y)),
            SignedPost::sign(&key(3), match_share(0)),
        ]);

        let mut first = ChainVerifier::new(PB);
        first.accept(&recs[0]).unwrap();
        first.accept(&recs[1]).unwrap();

        let mut second = ChainVerifier::resume(first.next_seq(), first.head(), PB);
        assert_eq!(second.accept(&recs[2]).unwrap(), Accepted::New);
        assert_eq!(second.head(), recs[2].hash);
    }

    #[test]
    fn a_resumed_verifier_still_rejects_a_fork() {
        let recs = chain(vec![
            SignedPost::sign(&key(1), like(Role::X)),
            SignedPost::sign(&key(2), like(Role::Y)),
        ]);
        let mut v = ChainVerifier::resume(1, ChainHash::genesis(), PB);
        assert_eq!(
            v.accept(&recs[1]),
            Err(VerifyError::ChainBroken { at_seq: 1 })
        );
    }

    #[test]
    fn genesis_is_domain_separated() {
        assert_ne!(ChainHash::genesis().0, [0u8; 32]);
    }

    #[test]
    fn editing_a_record_in_place_is_caught() {
        let mut recs = chain(vec![
            SignedPost::sign(&key(1), like(Role::X)),
            SignedPost::sign(&key(2), like(Role::Y)),
        ]);
        recs[1].post = SignedPost::sign(&key(2), match_share(2));
        let mut v = ChainVerifier::new(PB);

        v.accept(&recs[0]).unwrap();
        assert_eq!(
            v.accept(&recs[1]),
            Err(VerifyError::BadRecordHash { at_seq: 1 })
        );
    }

    #[test]
    fn backdating_a_timestamp_is_caught() {
        let mut recs = chain(vec![SignedPost::sign(&key(1), like(Role::X))]);
        recs[0].posted_at_ms -= 60_000;
        let mut v = ChainVerifier::new(PB);

        assert_eq!(
            v.accept(&recs[0]),
            Err(VerifyError::BadRecordHash { at_seq: 0 })
        );
    }

    #[test]
    fn dropping_a_record_breaks_the_chain() {
        let recs = chain(vec![
            SignedPost::sign(&key(1), like(Role::X)),
            SignedPost::sign(&key(2), like(Role::Y)),
            SignedPost::sign(&key(3), match_share(0)),
        ]);
        let mut v = ChainVerifier::new(PB);
        v.accept(&recs[0]).unwrap();

        assert_eq!(
            v.accept(&recs[2]),
            Err(VerifyError::SeqGap {
                expected: 1,
                found: 2
            })
        );
    }

    #[test]
    fn reordering_records_breaks_the_chain() {
        let recs = chain(vec![
            SignedPost::sign(&key(1), like(Role::X)),
            SignedPost::sign(&key(2), like(Role::Y)),
        ]);
        let mut swapped = recs.clone();
        swapped.swap(0, 1);
        swapped[0].seq = 0;
        let mut v = ChainVerifier::new(PB);

        assert!(v.accept(&swapped[0]).is_err());
    }

    #[test]
    fn replayed_content_is_flagged_as_duplicate() {
        let post = SignedPost::sign(&key(1), like(Role::X));
        let recs = chain(vec![post.clone(), post]);
        let mut v = ChainVerifier::new(PB);

        assert_eq!(v.accept(&recs[0]).unwrap(), Accepted::New);
        assert_eq!(
            v.accept(&recs[1]).unwrap(),
            Accepted::Duplicate,
            "a replayed like submission must not be processed twice"
        );
    }

    #[test]
    fn malformed_payload_is_rejected_even_when_correctly_signed() {
        let bad = Payload::TripleRoundB(TripleRoundB {
            epoch: Epoch(1),
            pair_id: pid(),
            from: MemberIdx(1),
            to: MemberIdx(1),
            cross: PaillierCt(vec![0u8; 2 * PB]),
        });
        let recs = chain(vec![SignedPost::sign(&key(1), bad)]);
        let mut v = ChainVerifier::new(PB);

        assert!(matches!(v.accept(&recs[0]), Err(VerifyError::Malformed(_))));
    }

    #[test]
    fn equivocation_shows_up_as_divergent_heads() {
        let shared = SignedPost::sign(&key(1), like(Role::X));
        let to_cate = chain(vec![
            shared.clone(),
            SignedPost::sign(&key(2), like(Role::Y)),
        ]);
        let to_dennis = chain(vec![shared, SignedPost::sign(&key(3), match_share(0))]);

        let mut cate = ChainVerifier::new(PB);
        let mut dennis = ChainVerifier::new(PB);
        for r in &to_cate {
            cate.accept(r).unwrap();
        }
        for r in &to_dennis {
            dennis.accept(r).unwrap();
        }

        assert_eq!(cate.next_seq(), dennis.next_seq());
        assert_ne!(
            cate.head(),
            dennis.head(),
            "divergent histories at the same length must produce different heads"
        );
    }

    #[test]
    fn identical_histories_agree() {
        let recs = chain(vec![
            SignedPost::sign(&key(1), like(Role::X)),
            SignedPost::sign(&key(2), like(Role::Y)),
        ]);
        let mut a = ChainVerifier::new(PB);
        let mut b = ChainVerifier::new(PB);
        for r in &recs {
            a.accept(r).unwrap();
            b.accept(r).unwrap();
        }

        assert_eq!(a.head(), b.head());
    }
}
