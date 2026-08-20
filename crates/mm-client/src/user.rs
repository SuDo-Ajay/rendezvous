// Alice and Bob

use crate::identity::{Identity, PairContext, Peer};
use crate::member::{fp_to_scalar, scalar_to_fp};
use ed25519_dalek::SigningKey;
use mm_core::field::{share, Fp};
use mm_wire::envelope::{BoardRecord, SignedPost};
use mm_wire::ids::{Epoch, MemberIdx, PairId, PairScope, Role, UserId};
use mm_wire::payload::{LikeSubmission, Payload, Profile, SealedBox, COMMITTEE_SIZE};
use mm_wire::seal::{open_scalar, seal_scalar, SealContext};
use rand::{CryptoRng, RngCore};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use web_time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Match,
    NoMatch,
    // The three shares summed to something that is not a bit. Reported rather than rounded to no match
    Inconsistent(u128),
}

// One pair's timing, entirely from this device's clock
#[derive(Clone, Debug, Serialize)]
pub struct PairLatency {
    pub pair_hex: String,
    pub role: &'static str,
    // True when the peer had already submitted before we did
    pub was_second: bool,
    // Wall clock at submission
    pub submitted_wall_ms: u64,
    // Sharing, sealing and signing, before anything touched the network
    pub prepare_us: u64,
    pub second_submission_us: Option<u64>,
    pub first_share_us: Option<u64>,
    pub last_share_us: Option<u64>,
    // Opening three boxes and summing
    pub reconstruct_us: Option<u64>,
    // Our own submission to answer
    pub completed_us: Option<u64>,
    pub shares_seen: usize,
    // Subscription drops during this window
    pub reconnects: u32,
    #[serde(skip)]
    started: Option<Instant>,
}

impl PairLatency {
    fn new(pair: PairId, role: Role, was_second: bool, prepare_us: u64) -> PairLatency {
        PairLatency {
            pair_hex: hex::encode(pair.0),
            role: match role {
                Role::X => "X",
                Role::Y => "Y",
            },
            was_second,
            submitted_wall_ms: now_ms(),
            prepare_us,
            second_submission_us: None,
            first_share_us: None,
            last_share_us: None,
            reconstruct_us: None,
            completed_us: None,
            shares_seen: 0,
            reconnects: 0,
            started: Some(Instant::now()),
        }
    }

    fn since_start(&self) -> u64 {
        self.started
            .map(|t| t.elapsed().as_micros() as u64)
            .unwrap_or(0)
    }

    pub fn protocol_us(&self) -> Option<u64> {
        Some(
            self.completed_us?
                .saturating_sub(self.second_submission_us?),
        )
    }
}

struct RosterView {
    signing_pk: [u8; 32],
    hpke_pk: [u8; 32],
}

struct UserPair {
    // The epoch this pair was submitted in
    epoch: Epoch,
    // Who this pair is with
    peer: UserId,
    ctx: PairContext,
    submitted: bool,
    peer_submitted: bool,
    // Opened shares, keyed by member index so a repeat cannot be counted twice
    shares: BTreeMap<u8, Fp>,
    outcome: Option<Outcome>,
    latency: Option<PairLatency>,
}

pub struct UserEngine {
    identity: Identity,
    epoch: Epoch,
    scope: PairScope,
    // Committee keys per epoch
    rosters: HashMap<u64, BTreeMap<u8, RosterView>>,
    pairs: HashMap<PairId, UserPair>,
    // Roles already submitted for each pair seen on the board, as a bitmask
    seen_submissions: HashMap<PairId, u8>,
    // Public profiles, newest per author
    directory: HashMap<UserId, Profile>,
    // Whether the board already holds a profile authored by us
    published_profile: bool,
    // Our own most recent profile, read back off the board
    own_profile: Option<Profile>,
    pair_index: HashMap<PairId, (UserId, [u8; 32])>,
    // Registered peers
    peers: HashMap<UserId, Peer>,
}

impl UserEngine {
    pub fn new(identity: Identity, epoch: Epoch, scope: PairScope) -> UserEngine {
        UserEngine {
            identity,
            epoch,
            scope,
            rosters: HashMap::new(),
            pairs: HashMap::new(),
            seen_submissions: HashMap::new(),
            directory: HashMap::new(),
            published_profile: false,
            own_profile: None,
            peers: HashMap::new(),
            pair_index: HashMap::new(),
        }
    }

    pub fn identity(&self) -> &Identity {
        &self.identity
    }

    pub fn roster_complete(&self) -> bool {
        self.rosters.get(&self.epoch.0).map_or(0, |r| r.len()) == COMMITTEE_SIZE
    }

    // The registration post. Send once
    pub fn registration(&self) -> SignedPost {
        SignedPost::sign(self.identity.signing_key(), self.identity.registration())
    }

    // Express a like (true) or an ignore (false) toward peer
    pub fn submit<R: RngCore + CryptoRng>(
        &mut self,
        peer: &Peer,
        like: bool,
        rng: &mut R,
    ) -> Result<(PairId, SignedPost), UserError> {
        let t0 = Instant::now();
        let ctx = self.identity.pair_with(peer, self.scope);
        let pair_id = ctx.pair_id;

        // A decision may be re entered in a later epoch, but only if it never resolved
        if let Some(existing) = self.pairs.get(&pair_id) {
            if existing.outcome.is_some() {
                return Err(UserError::AlreadyResolved);
            }
            if existing.submitted && existing.epoch >= self.epoch {
                return Err(UserError::AlreadySubmitted);
            }
        }

        if !self.roster_complete() {
            return Err(UserError::RosterIncomplete);
        }

        let bit = Fp(if like { 1 } else { 0 });
        let parts = share(bit, COMMITTEE_SIZE, rng);
        let mut sealed: Vec<SealedBox> = Vec::with_capacity(COMMITTEE_SIZE);
        for i in 0..COMMITTEE_SIZE {
            let member = self
                .rosters
                .get(&self.epoch.0)
                .and_then(|r| r.get(&(i as u8)))
                .ok_or(UserError::RosterIncomplete)?;
            sealed.push(
                seal_scalar(
                    &member.hpke_pk,
                    SealContext::LikeShare {
                        epoch: self.epoch,
                        pair_id,
                        role: ctx.role,
                        member: MemberIdx(i as u8),
                    },
                    &fp_to_scalar(parts[i]).0,
                    rng,
                )
                .map_err(|_| UserError::Seal)?,
            );
        }

        let payload = Payload::LikeSubmission(LikeSubmission {
            epoch: self.epoch,
            pair_id,
            role: ctx.role,
            shares: sealed,
            reply_pk: ctx.reply_pk(),
        });
        let post = SignedPost::sign(&ctx.pseudonym, payload);

        let peer_bit = 1u8 << role_bit(ctx.role.opposite());
        let peer_submitted = self
            .seen_submissions
            .get(&pair_id)
            .map_or(false, |m| m & peer_bit != 0);
        let prepare_us = t0.elapsed().as_micros() as u64;

        let peer_id = peer.user_id;
        let entry = self.pairs.entry(pair_id).or_insert_with(|| UserPair {
            epoch: self.epoch,
            peer: peer_id,
            ctx,
            submitted: false,
            peer_submitted,
            shares: BTreeMap::new(),
            outcome: None,
            latency: None,
        });
        entry.epoch = self.epoch;
        entry.shares.clear();
        entry.peer_submitted = peer_submitted;
        entry.submitted = true;
        // Clock starts here
        entry.latency = Some(PairLatency::new(
            pair_id,
            entry.ctx.role,
            peer_submitted,
            prepare_us,
        ));

        Ok((pair_id, post))
    }

    pub fn pair_id_for(&self, peer: &Peer) -> PairId {
        self.identity.pair_with(peer, self.scope).pair_id
    }

    // Consume one verified board record
    pub fn on_record(&mut self, rec: &BoardRecord) {
        match &rec.post.payload {
            Payload::Register(reg) => {
                if let Ok(peer) = Peer::from_registration(&rec.post.author, reg) {
                    if peer.user_id == self.identity.user_id() {
                        return;
                    }
                    if self.peers.insert(peer.user_id, peer).is_none() {
                        let ctx = self.identity.pair_with(&peer, self.scope);
                        self.pair_index
                            .insert(ctx.pair_id, (peer.user_id, ctx.pseudonym_pk()));
                    }
                }
            }
            Payload::CommitteeKeys(k) => {
                self.rosters
                    .entry(k.epoch.0)
                    .or_default()
                    .entry(k.member.0)
                    .or_insert(RosterView {
                        signing_pk: rec.post.author,
                        hpke_pk: k.hpke_pk,
                    });
            }
            Payload::LikeSubmission(l) => {
                let seen = self.seen_submissions.entry(l.pair_id).or_insert(0);
                *seen |= 1u8 << role_bit(l.role);
                let both = *seen == 0b11;

                if let Some((peer_id, pseudonym)) = self.pair_index.get(&l.pair_id).copied() {
                    if pseudonym == rec.post.author {
                        let newer = self
                            .pairs
                            .get(&l.pair_id)
                            .map_or(true, |p| l.epoch > p.epoch && p.outcome.is_none());
                        if newer {
                            if let Some(peer) = self.peers.get(&peer_id).copied() {
                                let ctx = self.identity.pair_with(&peer, self.scope);
                                self.pairs.insert(
                                    l.pair_id,
                                    UserPair {
                                        epoch: l.epoch,
                                        peer: peer_id,
                                        ctx,
                                        submitted: true,
                                        peer_submitted: false,
                                        shares: BTreeMap::new(),
                                        outcome: None,
                                        latency: None,
                                    },
                                );
                            }
                        }
                    }
                }
                if let Some(p) = self.pairs.get_mut(&l.pair_id) {
                    if l.role != p.ctx.role {
                        p.peer_submitted = true;
                    }

                    if both {
                        if let Some(lat) = p.latency.as_mut() {
                            if lat.second_submission_us.is_none() {
                                lat.second_submission_us = Some(lat.since_start());
                            }
                        }
                    }
                }
            }
            Payload::Profile(profile) => {
                if UserId::from_verifying_key(&rec.post.author) == self.identity.user_id() {
                    self.published_profile = true;
                    self.own_profile = Some(profile.clone());
                }

                self.directory.insert(
                    UserId::from_verifying_key(&rec.post.author),
                    profile.clone(),
                );
            }
            Payload::MatchShare(ms) => self.absorb_match_share(rec, ms),
            _ => {}
        }
    }

    fn absorb_match_share(&mut self, rec: &BoardRecord, ms: &mm_wire::payload::MatchShare) {
        let authentic = self
            .rosters
            .get(&ms.epoch.0)
            .and_then(|r| r.get(&ms.member.0))
            .map_or(false, |m| m.signing_pk == rec.post.author);
        if !authentic {
            return;
        }

        let Some(p) = self.pairs.get_mut(&ms.pair_id) else {
            return;
        };

        if ms.epoch != p.epoch || p.outcome.is_some() || p.shares.contains_key(&ms.member.0) {
            return;
        }

        let ctx = SealContext::MatchShare {
            epoch: p.epoch,
            pair_id: ms.pair_id,
            member: ms.member,
            role: p.ctx.role,
        };
        let Ok(raw) = open_scalar(&p.ctx.reply, ctx, ms.for_role(p.ctx.role)) else {
            return;
        };

        let elapsed = p.latency.as_ref().map(|l| l.since_start());
        p.shares
            .insert(ms.member.0, scalar_to_fp(&mm_wire::payload::Scalar(raw)));

        if let (Some(l), Some(us)) = (p.latency.as_mut(), elapsed) {
            l.shares_seen = p.shares.len();
            if l.first_share_us.is_none() {
                l.first_share_us = Some(us);
            }
            l.last_share_us = Some(us);
        }

        if p.shares.len() == COMMITTEE_SIZE {
            let t = Instant::now();
            let sum = p.shares.values().fold(Fp::ZERO, |acc, s| acc.add(*s));
            let reconstruct_us = t.elapsed().as_micros() as u64;

            p.outcome = Some(match sum.0 {
                0 => Outcome::NoMatch,
                1 => Outcome::Match,
                other => Outcome::Inconsistent(other),
            });
            if let Some(l) = p.latency.as_mut() {
                l.reconstruct_us = Some(reconstruct_us);
                l.completed_us = Some(l.since_start());
            }
        }
    }

    // Tell the engine the board subscription dropped and came back
    pub fn set_epoch(&mut self, epoch: Epoch) {
        self.epoch = epoch;
    }

    pub fn epoch(&self) -> Epoch {
        self.epoch
    }

    pub fn note_reconnect(&mut self) {
        for p in self.pairs.values_mut() {
            if p.outcome.is_none() {
                if let Some(l) = p.latency.as_mut() {
                    l.reconnects += 1;
                }
            }
        }
    }

    // Whether the other side of this pair has already posted
    pub fn has_published_profile(&self) -> bool {
        self.published_profile
    }

    // What this device last published about itself, as the board holds it
    pub fn own_profile(&self) -> Option<&Profile> {
        self.own_profile.as_ref()
    }

    // A registered peer's keys, if we have seen their registration
    pub fn peer(&self, user: &UserId) -> Option<Peer> {
        self.peers.get(user).copied()
    }

    pub fn known_peers(&self) -> usize {
        self.peers.len()
    }

    // Everyone who has published a profile, excluding ourselves
    pub fn directory(&self) -> Vec<(UserId, &Profile)> {
        let me = self.identity.user_id();
        let mut v: Vec<(UserId, &Profile)> = self
            .directory
            .iter()
            .filter(|(u, _)| **u != me)
            .map(|(u, p)| (*u, p))
            .collect();
        v.sort_by(|a, b| a.1.display_name.cmp(&b.1.display_name).then(a.0.cmp(&b.0)));
        v
    }

    pub fn profile_of(&self, user: &UserId) -> Option<&Profile> {
        self.directory.get(user)
    }

    pub fn peer_submitted(&self, pair: &PairId) -> bool {
        let mine = self.pairs.get(pair).map(|p| p.ctx.role);
        let seen = self.seen_submissions.get(pair).copied().unwrap_or(0);
        match mine {
            Some(role) => seen & (1u8 << role_bit(role.opposite())) != 0,
            None => seen != 0,
        }
    }

    // Whether a decision has been made for this pair in the current epoch
    pub fn has_submitted(&self, pair: &PairId) -> bool {
        self.pairs
            .get(pair)
            .map_or(false, |p| p.submitted && p.epoch >= self.epoch)
    }

    pub fn outcome(&self, pair: &PairId) -> Option<Outcome> {
        self.pairs.get(pair).and_then(|p| p.outcome)
    }

    pub fn latency(&self, pair: &PairId) -> Option<&PairLatency> {
        self.pairs.get(pair).and_then(|p| p.latency.as_ref())
    }

    // Every completed pair's timing, for the harness to write out
    pub fn completed(&self) -> Vec<&PairLatency> {
        self.pairs
            .values()
            .filter(|p| p.outcome.is_some())
            .filter_map(|p| p.latency.as_ref())
            .collect()
    }

    pub fn pending(&self) -> usize {
        self.pairs
            .values()
            .filter(|p| p.submitted && p.outcome.is_none())
            .count()
    }

    // Decisions that never resolved before their epoch ended
    pub fn stale_pairs(&self) -> Vec<(PairId, UserId)> {
        let mut v: Vec<(PairId, UserId)> = self
            .pairs
            .iter()
            .filter(|(_, p)| p.submitted && p.outcome.is_none() && p.epoch < self.epoch)
            .map(|(id, p)| (*id, p.peer))
            .collect();
        v.sort_by(|a, b| a.0 .0.cmp(&b.0 .0));
        v
    }

    // Pairs this device has state for
    pub fn tracked_pairs(&self) -> usize {
        self.pairs.len()
    }

    // Recover a pair's context after a restart
    pub fn resume_pair(&mut self, peer: &Peer) -> PairId {
        let ctx = self.identity.pair_with(peer, self.scope);
        let id = ctx.pair_id;
        let peer_id = peer.user_id;
        self.pairs.entry(id).or_insert_with(|| UserPair {
            epoch: self.epoch,
            peer: peer_id,
            ctx,
            submitted: true,
            peer_submitted: true,
            shares: BTreeMap::new(),
            outcome: None,
            latency: None,
        });
        id
    }

    pub fn pseudonym_for(&self, peer: &Peer) -> SigningKey {
        self.identity.pair_with(peer, self.scope).pseudonym
    }
}

fn role_bit(r: Role) -> u8 {
    match r {
        Role::X => 0,
        Role::Y => 1,
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum UserError {
    #[error("the committee roster is not complete; cannot seal like shares yet")]
    RosterIncomplete,
    #[error("already submitted for this pair in this epoch")]
    AlreadySubmitted,
    #[error("this pair has already resolved; the answer does not change by asking again")]
    AlreadyResolved,
    #[error("failed to seal a like share")]
    Seal,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::CommitteeIdentity;
    use crate::member::MemberEngine;
    use mm_wire::envelope::ChainHash;
    use rand::SeedableRng;

    const BITS: usize = 1024;
    const PB: usize = BITS / 8;

    fn rng() -> rand_chacha::ChaCha20Rng {
        rand_chacha::ChaCha20Rng::seed_from_u64(2718)
    }

    fn record(seq: u64, sk: &SigningKey, payload: Payload) -> BoardRecord {
        BoardRecord::append(
            &ChainHash::genesis(),
            seq,
            1_700_000_000_000,
            SignedPost::sign(sk, payload),
        )
    }

    fn wrap(seq: u64, post: SignedPost) -> BoardRecord {
        BoardRecord::append(&ChainHash::genesis(), seq, 1_700_000_000_000, post)
    }

    fn peer_of(id: &Identity) -> Peer {
        Peer {
            user_id: id.user_id(),
            signing_pk: id.verifying_key_bytes(),
            dh_pk: id.dh_public(),
            sortition_pk: id.sortition_pk(),
        }
    }

    struct World {
        members: Vec<MemberEngine>,
        member_keys: Vec<SigningKey>,
        alice: UserEngine,
        bob: UserEngine,
        seq: u64,
    }

    impl World {
        fn new<R: RngCore + CryptoRng>(r: &mut R) -> World {
            let mut members = Vec::new();
            let mut member_keys = Vec::new();
            for i in 0..COMMITTEE_SIZE {
                let id = Identity::from_master(&[0xC0 + i as u8; 32]);
                let c = CommitteeIdentity::generate(&id, Epoch(1), MemberIdx(i as u8), BITS, r);
                member_keys.push(c.signing_key().clone());
                members.push(MemberEngine::new(c, PB, 16, r));
            }
            let alice = UserEngine::new(
                Identity::from_master(&[0xA1; 32]),
                Epoch(1),
                PairScope::Persistent,
            );
            let bob = UserEngine::new(
                Identity::from_master(&[0xB0; 32]),
                Epoch(1),
                PairScope::Persistent,
            );
            let mut w = World {
                members,
                member_keys,
                alice,
                bob,
                seq: 0,
            };
            for i in 0..COMMITTEE_SIZE {
                let a = w.members[i].announcement();
                w.deliver(record(w.seq, &w.member_keys[i], a), &mut *r);
            }
            w
        }

        // Push a record to everyone, then whatever the members emit, until quiet
        fn deliver<R: RngCore + CryptoRng>(&mut self, rec: BoardRecord, r: &mut R) {
            let mut queue = vec![rec];
            while let Some(rec) = queue.pop() {
                self.seq += 1;
                self.alice.on_record(&rec);
                self.bob.on_record(&rec);
                for i in 0..self.members.len() {
                    for p in self.members[i].on_record(&rec, r) {
                        queue.push(record(self.seq, &self.member_keys[i], p));
                        self.seq += 1;
                    }
                }
            }
        }
    }

    // Rotate to a new epoch
    fn roll_epoch<R: RngCore + CryptoRng>(w: &mut World, epoch: Epoch, r: &mut R) {
        for i in 0..COMMITTEE_SIZE {
            let id = Identity::from_master(&[0xC0 + i as u8; 32]);
            let c = CommitteeIdentity::derive(&id, epoch, MemberIdx(i as u8), BITS);
            let post = SignedPost::sign(c.signing_key(), c.announcement());
            let rec = wrap(700 + i as u64, post);
            w.alice.on_record(&rec);
            w.bob.on_record(&rec);
        }
        let _ = r;
        w.alice.set_epoch(epoch);
        w.bob.set_epoch(epoch);
    }

    fn run(x: bool, y: bool) -> (Outcome, Outcome) {
        let mut r = rng();
        let mut w = World::new(&mut r);
        let (pa, pb) = (peer_of(w.bob.identity()), peer_of(w.alice.identity()));

        let (id, post) = w.alice.submit(&pa, x, &mut r).unwrap();
        w.deliver(wrap(w.seq, post), &mut r);
        let (id2, post) = w.bob.submit(&pb, y, &mut r).unwrap();
        assert_eq!(id, id2, "both sides must land on the same pair");
        w.deliver(wrap(w.seq, post), &mut r);

        (w.alice.outcome(&id).unwrap(), w.bob.outcome(&id).unwrap())
    }

    #[test]
    fn a_mutual_like_matches_for_both_users() {
        assert_eq!(run(true, true), (Outcome::Match, Outcome::Match));
    }

    #[test]
    fn anything_less_than_mutual_does_not_match() {
        assert_eq!(run(true, false), (Outcome::NoMatch, Outcome::NoMatch));
        assert_eq!(run(false, true), (Outcome::NoMatch, Outcome::NoMatch));
        assert_eq!(run(false, false), (Outcome::NoMatch, Outcome::NoMatch));
    }

    #[test]
    fn an_ignore_still_produces_a_submission() {
        // Otherwise the presence of a post would itself reveal interest
        let mut r = rng();
        let mut w = World::new(&mut r);
        let pa = peer_of(w.bob.identity());
        let (_, post) = w.alice.submit(&pa, false, &mut r).unwrap();
        assert!(matches!(post.payload, Payload::LikeSubmission(_)));
    }

    #[test]
    fn cannot_submit_before_the_roster_is_known() {
        let mut r = rng();
        let mut alice = UserEngine::new(
            Identity::from_master(&[0xA1; 32]),
            Epoch(1),
            PairScope::Persistent,
        );
        let bob = Identity::from_master(&[0xB0; 32]);
        assert_eq!(
            alice.submit(&peer_of(&bob), true, &mut r),
            Err(UserError::RosterIncomplete)
        );
    }

    #[test]
    fn cannot_submit_twice_in_one_epoch() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        let pa = peer_of(w.bob.identity());
        w.alice.submit(&pa, true, &mut r).unwrap();
        assert_eq!(
            w.alice.submit(&pa, false, &mut r),
            Err(UserError::AlreadySubmitted)
        );
    }

    // A decision that outlived its epoch can never be computed
    fn an_unresolved_decision_is_re_entered_in_the_next_epoch() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        let pa = peer_of(w.bob.identity());
        let (id, _) = w.alice.submit(&pa, true, &mut r).unwrap();

        assert!(
            w.alice.stale_pairs().is_empty(),
            "not stale while its epoch is current"
        );

        roll_epoch(&mut w, Epoch(2), &mut r);
        assert_eq!(
            w.alice.stale_pairs(),
            vec![(id, w.bob.identity().user_id())]
        );

        // It can be submitted again, against the new committee
        let (again, _) = w.alice.submit(&pa, true, &mut r).unwrap();
        assert_eq!(again, id, "the same two people are still the same pair");
        assert_eq!(w.alice.pairs[&id].epoch, Epoch(2));
        assert!(
            w.alice.stale_pairs().is_empty(),
            "no longer stale once re-entered"
        );
    }

    #[test]
    fn a_resolved_decision_is_never_re_entered() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        let (pa, pb) = (peer_of(w.bob.identity()), peer_of(w.alice.identity()));

        let (id, post) = w.alice.submit(&pa, true, &mut r).unwrap();
        w.deliver(wrap(w.seq, post), &mut r);
        let (_, post) = w.bob.submit(&pb, false, &mut r).unwrap();
        w.deliver(wrap(w.seq, post), &mut r);
        assert_eq!(w.alice.outcome(&id), Some(Outcome::NoMatch));

        roll_epoch(&mut w, Epoch(2), &mut r);
        assert!(w.alice.stale_pairs().is_empty(), "resolved pairs are done");
        assert_eq!(
            w.alice.submit(&pa, true, &mut r),
            Err(UserError::AlreadyResolved)
        );
    }

    #[test]
    fn a_re_entry_does_not_carry_the_old_epochs_shares_or_timing() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        let pa = peer_of(w.bob.identity());
        let (id, _) = w.alice.submit(&pa, true, &mut r).unwrap();

        let role = w.alice.pairs[&id].ctx.role;
        let reply = w.alice.pairs[&id].ctx.reply_pk();
        let sealed = seal_scalar(
            &reply,
            SealContext::MatchShare {
                epoch: Epoch(1),
                pair_id: id,
                member: MemberIdx(0),
                role,
            },
            &[1u8; 16],
            &mut r,
        )
        .unwrap();
        w.alice.on_record(&record(
            800,
            &w.member_keys[0],
            Payload::MatchShare(mm_wire::payload::MatchShare {
                epoch: Epoch(1),
                pair_id: id,
                member: MemberIdx(0),
                sealed_for_x: sealed.clone(),
                sealed_for_y: sealed,
            }),
        ));
        assert_eq!(w.alice.pairs[&id].shares.len(), 1);

        roll_epoch(&mut w, Epoch(2), &mut r);
        w.alice.submit(&pa, true, &mut r).unwrap();
        assert!(
            w.alice.pairs[&id].shares.is_empty(),
            "a share from the previous committee cannot count toward the new one"
        );
    }

    // The attack the roster check exists for
    #[test]
    fn a_manufactured_match_share_is_rejected() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        let (pa, pb) = (peer_of(w.bob.identity()), peer_of(w.alice.identity()));

        let (id, post) = w.alice.submit(&pa, true, &mut r).unwrap();
        w.deliver(wrap(w.seq, post), &mut r);

        let ctx = w.alice.pairs[&id].ctx.reply_pk();
        let forged = Payload::MatchShare(mm_wire::payload::MatchShare {
            epoch: Epoch(1),
            pair_id: id,
            member: MemberIdx(0),
            sealed_for_x: seal_scalar(
                &ctx,
                SealContext::MatchShare {
                    epoch: Epoch(1),
                    pair_id: id,
                    member: MemberIdx(0),
                    role: w.alice.pairs[&id].ctx.role,
                },
                &[9u8; 16],
                &mut r,
            )
            .unwrap(),
            sealed_for_y: seal_scalar(
                &ctx,
                SealContext::MatchShare {
                    epoch: Epoch(1),
                    pair_id: id,
                    member: MemberIdx(0),
                    role: w.alice.pairs[&id].ctx.role.opposite(),
                },
                &[9u8; 16],
                &mut r,
            )
            .unwrap(),
        });
        let outsider = SigningKey::from_bytes(&[0xEE; 32]);
        w.alice.on_record(&record(999, &outsider, forged));

        assert!(
            w.alice.pairs[&id].shares.is_empty(),
            "sealing correctly is not authorisation; only the roster is"
        );

        let (_, post) = w.bob.submit(&pb, true, &mut r).unwrap();
        w.deliver(wrap(w.seq, post), &mut r);
        assert_eq!(w.alice.outcome(&id), Some(Outcome::Match));
    }

    #[test]
    fn a_repeated_match_share_is_not_counted_twice() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        let (pa, pb) = (peer_of(w.bob.identity()), peer_of(w.alice.identity()));
        let (id, post) = w.alice.submit(&pa, true, &mut r).unwrap();
        w.deliver(wrap(w.seq, post), &mut r);
        let (_, post) = w.bob.submit(&pb, true, &mut r).unwrap();
        w.deliver(wrap(w.seq, post), &mut r);

        assert_eq!(w.alice.outcome(&id), Some(Outcome::Match));
        assert_eq!(w.alice.pairs[&id].shares.len(), COMMITTEE_SIZE);
    }

    #[test]
    fn the_second_submitter_is_the_one_who_measures_the_protocol() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        let (pa, pb) = (peer_of(w.bob.identity()), peer_of(w.alice.identity()));

        let (id, post) = w.alice.submit(&pa, true, &mut r).unwrap();
        w.deliver(wrap(w.seq, post), &mut r);
        let (_, post) = w.bob.submit(&pb, true, &mut r).unwrap();
        w.deliver(wrap(w.seq, post), &mut r);

        assert!(
            !w.alice.latency(&id).unwrap().was_second,
            "Alice waited on a human"
        );
        assert!(
            w.bob.latency(&id).unwrap().was_second,
            "Bob's window is the protocol's"
        );
    }

    #[test]
    fn a_completed_pair_has_a_coherent_timeline() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        let (pa, pb) = (peer_of(w.bob.identity()), peer_of(w.alice.identity()));
        let (id, post) = w.alice.submit(&pa, true, &mut r).unwrap();
        w.deliver(wrap(w.seq, post), &mut r);
        let (_, post) = w.bob.submit(&pb, true, &mut r).unwrap();
        w.deliver(wrap(w.seq, post), &mut r);

        let l = w.bob.latency(&id).unwrap();
        assert_eq!(l.shares_seen, COMMITTEE_SIZE);
        assert_eq!(l.reconnects, 0);
        assert!(l.prepare_us > 0, "sharing and three seals is not free");
        let (first, last, done) = (
            l.first_share_us.unwrap(),
            l.last_share_us.unwrap(),
            l.completed_us.unwrap(),
        );
        assert!(first <= last, "first share cannot follow the last");
        assert!(last <= done);
        assert!(l.reconstruct_us.is_some());
        assert!(l.submitted_wall_ms > 0);
    }

    #[test]
    fn a_pair_is_bound_to_the_epoch_it_was_submitted_in() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        let (pa, pb) = (peer_of(w.bob.identity()), peer_of(w.alice.identity()));

        let (id, post) = w.alice.submit(&pa, true, &mut r).unwrap();
        w.deliver(wrap(w.seq, post), &mut r);
        let (_, post) = w.bob.submit(&pb, true, &mut r).unwrap();
        w.deliver(wrap(w.seq, post), &mut r);
        assert_eq!(w.alice.outcome(&id), Some(Outcome::Match));
        assert_eq!(
            w.alice.pairs[&id].epoch,
            Epoch(1),
            "the pair remembers its own epoch"
        );

        w.alice.set_epoch(Epoch(2));
        assert_eq!(w.alice.epoch(), Epoch(2));
        assert_eq!(w.alice.outcome(&id), Some(Outcome::Match));
    }

    #[test]
    fn a_share_from_another_epoch_is_not_counted() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        let pa = peer_of(w.bob.identity());
        let (id, post) = w.alice.submit(&pa, true, &mut r).unwrap();
        w.deliver(wrap(w.seq, post), &mut r);

        let role = w.alice.pairs[&id].ctx.role;
        let reply = w.alice.pairs[&id].ctx.reply_pk();
        let sealed = |epoch: Epoch, r: &mut rand_chacha::ChaCha20Rng| {
            seal_scalar(
                &reply,
                SealContext::MatchShare {
                    epoch,
                    pair_id: id,
                    member: MemberIdx(0),
                    role,
                },
                &[1u8; 16],
                r,
            )
            .unwrap()
        };
        let wrong = Payload::MatchShare(mm_wire::payload::MatchShare {
            epoch: Epoch(9),
            pair_id: id,
            member: MemberIdx(0),
            sealed_for_x: sealed(Epoch(9), &mut r),
            sealed_for_y: sealed(Epoch(9), &mut r),
        });
        w.alice.on_record(&record(900, &w.member_keys[0], wrong));

        assert!(
            w.alice.pairs[&id].shares.is_empty(),
            "a share addressed to a different epoch belongs to a different committee"
        );
    }

    #[test]
    fn reconnects_are_recorded_against_pairs_still_in_flight() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        let pa = peer_of(w.bob.identity());
        let (id, post) = w.alice.submit(&pa, true, &mut r).unwrap();
        w.deliver(wrap(w.seq, post), &mut r);

        w.alice.note_reconnect();
        assert_eq!(w.alice.latency(&id).unwrap().reconnects, 1);
        assert_eq!(w.alice.pending(), 1);
    }

    #[test]
    fn both_devices_measure_the_same_protocol_window() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        let (pa, pb) = (peer_of(w.bob.identity()), peer_of(w.alice.identity()));

        let (id, post) = w.alice.submit(&pa, true, &mut r).unwrap();
        w.deliver(wrap(w.seq, post), &mut r);
        let (_, post) = w.bob.submit(&pb, true, &mut r).unwrap();
        w.deliver(wrap(w.seq, post), &mut r);

        let a = w.alice.latency(&id).unwrap();
        let b = w.bob.latency(&id).unwrap();

        let ap = a.protocol_us().expect("alice must see the window open");
        let bp = b.protocol_us().expect("bob must see the window open");

        assert!(
            ap <= a.completed_us.unwrap(),
            "the protocol window cannot exceed the window that contains it"
        );
        assert!(bp <= b.completed_us.unwrap());
        assert_eq!(a.second_submission_us.is_some(), true);
        assert_eq!(b.second_submission_us.is_some(), true);
    }

    #[test]
    fn the_protocol_window_is_unavailable_until_both_halves_are_posted() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        let pa = peer_of(w.bob.identity());
        let (id, post) = w.alice.submit(&pa, true, &mut r).unwrap();
        w.deliver(wrap(w.seq, post), &mut r);

        let l = w.alice.latency(&id).unwrap();
        assert!(
            l.second_submission_us.is_none(),
            "only one half is on the board"
        );
        assert_eq!(
            l.protocol_us(),
            None,
            "must not substitute a different measurement"
        );
    }

    #[test]
    fn registrations_build_a_peer_table_and_forgeries_do_not() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        let bob_id = w.bob.identity().user_id();

        let post = SignedPost::sign(
            w.bob.identity().signing_key(),
            w.bob.identity().registration(),
        );
        w.alice.on_record(&wrap(400, post));
        assert_eq!(
            w.alice.peer(&bob_id).map(|p| p.dh_pk),
            Some(w.bob.identity().dh_public())
        );

        let outsider = SigningKey::from_bytes(&[0xEE; 32]);
        let forged = Payload::Register(mm_wire::payload::Register {
            signing_pk: w.bob.identity().verifying_key_bytes(),
            dh_pk: [0xEE; 32],
            sortition_pk: mm_wire::sortition::SortitionPk([0u8; 32]),
        });
        w.alice.on_record(&record(401, &outsider, forged));
        assert_eq!(
            w.alice.peer(&bob_id).map(|p| p.dh_pk),
            Some(w.bob.identity().dh_public()),
            "a registration must not be able to describe anyone but its signer"
        );
    }

    #[test]
    fn a_rebuilt_pair_reports_as_submitted_without_a_timing() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        let pa = peer_of(w.bob.identity());
        let (id, post) = w.alice.submit(&pa, true, &mut r).unwrap();
        let rec = wrap(w.seq, post);
        w.deliver(rec.clone(), &mut r);

        let mut revived = UserEngine::new(
            Identity::from_master(&[0xA1; 32]),
            Epoch(1),
            PairScope::Persistent,
        );
        for i in 0..COMMITTEE_SIZE {
            let a = w.members[i].announcement();
            revived.on_record(&record(i as u64, &w.member_keys[i], a));
        }
        for id2 in [w.alice.identity(), w.bob.identity()] {
            revived.on_record(&wrap(
                500,
                SignedPost::sign(id2.signing_key(), id2.registration()),
            ));
        }
        revived.on_record(&rec);

        assert!(revived.has_submitted(&id), "the decision is on the board");
        assert!(
            revived.latency(&id).is_none(),
            "but this device never measured it"
        );
        assert_eq!(
            revived.submit(&pa, true, &mut r),
            Err(UserError::AlreadySubmitted),
            "so offering the tap would only lead to a refusal"
        );
    }

    #[test]
    fn a_replay_follows_the_newest_submission_not_the_first() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        let (pa, pb) = (peer_of(w.bob.identity()), peer_of(w.alice.identity()));

        let mut log: Vec<BoardRecord> = Vec::new();
        for i in 0..COMMITTEE_SIZE {
            let a = w.members[i].announcement();
            log.push(record(log.len() as u64, &w.member_keys[i], a));
        }
        for id in [w.alice.identity(), w.bob.identity()] {
            log.push(wrap(
                log.len() as u64,
                SignedPost::sign(id.signing_key(), id.registration()),
            ));
        }

        // Epoch 1 - Alice decides, and it never resolves
        let (id, post) = w.alice.submit(&pa, true, &mut r).unwrap();
        log.push(wrap(log.len() as u64, post));

        // Epoch 2 - a fresh committee, and the decision is re sent
        roll_epoch(&mut w, Epoch(2), &mut r);
        for i in 0..COMMITTEE_SIZE {
            let cid = Identity::from_master(&[0xC0 + i as u8; 32]);
            let c = CommitteeIdentity::derive(&cid, Epoch(2), MemberIdx(i as u8), BITS);
            log.push(wrap(
                log.len() as u64,
                SignedPost::sign(c.signing_key(), c.announcement()),
            ));
            w.members[i] = MemberEngine::new(c, PB, 16, &mut r);
            w.member_keys[i] = CommitteeIdentity::derive(&cid, Epoch(2), MemberIdx(i as u8), BITS)
                .signing_key()
                .clone();
        }
        let (_, post) = w.alice.submit(&pa, true, &mut r).unwrap();
        log.push(wrap(log.len() as u64, post));
        let (_, post) = w.bob.submit(&pb, true, &mut r).unwrap();
        log.push(wrap(log.len() as u64, post));

        // Run the epoch-2 committee over the whole history
        let mut cursor = 0usize;
        while cursor < log.len() {
            let rec = log[cursor].clone();
            cursor += 1;
            w.alice.on_record(&rec);
            for i in 0..w.members.len() {
                for p in w.members[i].on_record(&rec, &mut r) {
                    log.push(record(log.len() as u64, &w.member_keys[i], p));
                }
            }
        }
        assert_eq!(w.alice.outcome(&id), Some(Outcome::Match), "baseline");

        // Alice's tab is closed and reopened
        let mut revived = UserEngine::new(
            Identity::from_master(&[0xA1; 32]),
            Epoch(2),
            PairScope::Persistent,
        );
        for rec in &log {
            revived.on_record(rec);
        }
        assert_eq!(
            revived.outcome(&id),
            Some(Outcome::Match),
            "the replay must follow the re-sent decision, not the one it replaced"
        );
        assert!(
            revived.stale_pairs().is_empty(),
            "and must not queue it to be sent again"
        );
    }

    #[test]
    fn a_restarted_client_recovers_its_pairs_by_replaying_the_board() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        let (pa, pb) = (peer_of(w.bob.identity()), peer_of(w.alice.identity()));

        let mut log: Vec<BoardRecord> = Vec::new();
        for i in 0..COMMITTEE_SIZE {
            let a = w.members[i].announcement();
            log.push(record(log.len() as u64, &w.member_keys[i], a));
        }
        for id in [w.alice.identity(), w.bob.identity()] {
            log.push(wrap(
                log.len() as u64,
                SignedPost::sign(id.signing_key(), id.registration()),
            ));
        }

        let (id, post) = w.alice.submit(&pa, true, &mut r).unwrap();
        log.push(wrap(log.len() as u64, post));
        let (_, post) = w.bob.submit(&pb, true, &mut r).unwrap();
        log.push(wrap(log.len() as u64, post));

        let mut cursor = 0usize;
        while cursor < log.len() {
            let rec = log[cursor].clone();
            cursor += 1;
            w.alice.on_record(&rec);
            w.bob.on_record(&rec);
            for i in 0..w.members.len() {
                for p in w.members[i].on_record(&rec, &mut r) {
                    log.push(record(log.len() as u64, &w.member_keys[i], p));
                }
            }
        }
        assert_eq!(
            w.alice.outcome(&id),
            Some(Outcome::Match),
            "baseline must match"
        );

        let mut revived = UserEngine::new(
            Identity::from_master(&[0xA1; 32]),
            Epoch(1),
            PairScope::Persistent,
        );
        for rec in &log {
            revived.on_record(rec);
        }

        assert_eq!(
            revived.outcome(&id),
            Some(Outcome::Match),
            "a decision already made must survive a reload"
        );
        assert_eq!(revived.tracked_pairs(), 1);
        assert!(
            revived.latency(&id).is_none(),
            "this device never measured that window; a number here would be invented"
        );
    }

    #[test]
    fn the_directory_collects_profiles_and_excludes_ourselves() {
        let mut r = rng();
        let mut w = World::new(&mut r);

        let bob_profile = Profile {
            display_name: "Bob".into(),
            bio: "".into(),
            age: 29,
            photos: Vec::new(),
            prompts: Vec::new(),
        };
        let post = SignedPost::sign(
            w.bob.identity().signing_key(),
            w.bob.identity().profile_post(bob_profile.clone()).unwrap(),
        );
        w.alice.on_record(&wrap(500, post.clone()));
        w.bob.on_record(&wrap(500, post));

        let dir = w.alice.directory();
        assert_eq!(dir.len(), 1);
        assert_eq!(dir[0].0, w.bob.identity().user_id());
        assert_eq!(dir[0].1.display_name, "Bob");
        assert!(
            w.bob.directory().is_empty(),
            "a user does not list themselves"
        );
    }

    #[test]
    fn a_device_can_read_its_own_published_profile_back() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        assert!(w.alice.own_profile().is_none());

        let mine = Profile {
            display_name: "Ada".into(),
            bio: "first".into(),
            age: 30,
            photos: vec![mm_wire::payload::Photo {
                webp: b"RIFF\x00\x00\x00\x00WEBPxxxxxxxx".to_vec(),
            }],
            prompts: vec![mm_wire::payload::Prompt {
                id: 1,
                answer: "chess".into(),
            }],
        };
        let post = SignedPost::sign(
            w.alice.identity().signing_key(),
            w.alice.identity().profile_post(mine.clone()).unwrap(),
        );
        w.alice.on_record(&wrap(610, post.clone()));
        assert_eq!(w.alice.own_profile(), Some(&mine));

        let edited = Profile {
            bio: "second".into(),
            ..mine.clone()
        };
        let post2 = SignedPost::sign(
            w.alice.identity().signing_key(),
            w.alice.identity().profile_post(edited.clone()).unwrap(),
        );
        w.alice.on_record(&wrap(611, post2.clone()));
        assert_eq!(
            w.alice.own_profile().map(|p| p.bio.as_str()),
            Some("second")
        );

        let mut revived = UserEngine::new(
            Identity::from_master(&[0xA1; 32]),
            Epoch(1),
            PairScope::Persistent,
        );
        revived.on_record(&wrap(610, post));
        revived.on_record(&wrap(611, post2));
        assert_eq!(revived.own_profile(), Some(&edited));

        assert!(w.bob.own_profile().is_none());
    }

    #[test]
    fn publishing_is_a_fact_on_the_board_not_a_local_marker() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        assert!(!w.alice.has_published_profile());

        let mine = Profile {
            display_name: "Ada".into(),
            bio: String::new(),
            age: 30,
            photos: Vec::new(),
            prompts: Vec::new(),
        };
        let post = SignedPost::sign(
            w.alice.identity().signing_key(),
            w.alice.identity().profile_post(mine).unwrap(),
        );
        w.alice.on_record(&wrap(600, post.clone()));
        assert!(w.alice.has_published_profile());

        assert!(!w.bob.has_published_profile());
        w.bob.on_record(&wrap(600, post));
        assert!(!w.bob.has_published_profile());

        let mut revived = UserEngine::new(
            Identity::from_master(&[0xA1; 32]),
            Epoch(1),
            PairScope::Persistent,
        );
        assert!(!revived.has_published_profile());
        revived.on_record(&wrap(
            600,
            SignedPost::sign(
                w.alice.identity().signing_key(),
                w.alice
                    .identity()
                    .profile_post(Profile {
                        display_name: "Ada".into(),
                        bio: String::new(),
                        age: 30,
                        photos: Vec::new(),
                        prompts: Vec::new(),
                    })
                    .unwrap(),
            ),
        ));
        assert!(
            revived.has_published_profile(),
            "restore must not be pushed through setup again"
        );
    }

    #[test]
    fn a_later_profile_supersedes_an_earlier_one() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        let mk = |name: &str| Profile {
            display_name: name.into(),
            bio: "".into(),
            age: 30,
            photos: Vec::new(),
            prompts: Vec::new(),
        };
        for (seq, name) in [(500u64, "Bob"), (501, "Robert")] {
            let post = SignedPost::sign(
                w.bob.identity().signing_key(),
                w.bob.identity().profile_post(mk(name)).unwrap(),
            );
            w.alice.on_record(&wrap(seq, post));
        }
        assert_eq!(
            w.alice
                .profile_of(&w.bob.identity().user_id())
                .unwrap()
                .display_name,
            "Robert"
        );
    }

    #[test]
    fn a_profile_can_only_describe_the_device_that_signed_it() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        let outsider = SigningKey::from_bytes(&[0xEE; 32]);
        let post = SignedPost::sign(
            &outsider,
            Payload::Profile(Profile {
                display_name: "Bob".into(),
                bio: "".into(),
                age: 30,
                photos: Vec::new(),
                prompts: Vec::new(),
            }),
        );
        w.alice.on_record(&wrap(500, post));

        assert!(
            w.alice.profile_of(&w.bob.identity().user_id()).is_none(),
            "keying on the author means a profile cannot be attached to someone else"
        );
        assert_eq!(
            w.alice.directory().len(),
            1,
            "it is the outsider's own profile"
        );
    }

    #[test]
    fn latency_serialises_for_the_harness() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        let (pa, pb) = (peer_of(w.bob.identity()), peer_of(w.alice.identity()));
        let (id, post) = w.alice.submit(&pa, true, &mut r).unwrap();
        w.deliver(wrap(w.seq, post), &mut r);
        let (_, post) = w.bob.submit(&pb, true, &mut r).unwrap();
        w.deliver(wrap(w.seq, post), &mut r);

        let json = serde_json::to_string(w.bob.latency(&id).unwrap()).unwrap();
        assert!(json.contains("\"was_second\":true"));
        assert!(json.contains("completed_us"));
        assert!(
            !json.contains("started"),
            "Instant must not leak into the log"
        );
        assert_eq!(w.bob.completed().len(), 1);
    }

    #[test]
    fn a_restarted_user_recovers_its_pair_without_stored_state() {
        let mut r = rng();
        let mut w = World::new(&mut r);
        let (pa, pb) = (peer_of(w.bob.identity()), peer_of(w.alice.identity()));
        let (id, post) = w.alice.submit(&pa, true, &mut r).unwrap();
        w.deliver(wrap(w.seq, post), &mut r);

        // Alice's process dies before the answer arrives
        let mut revived = UserEngine::new(
            Identity::from_master(&[0xA1; 32]),
            Epoch(1),
            PairScope::Persistent,
        );
        for i in 0..COMMITTEE_SIZE {
            let a = w.members[i].announcement();
            revived.on_record(&record(i as u64, &w.member_keys[i], a));
        }
        assert_eq!(revived.resume_pair(&pa), id);

        // The committee finishes, the revived client picks the shares off the board
        let (_, post) = w.bob.submit(&pb, true, &mut r).unwrap();
        let mut queue = vec![wrap(w.seq, post)];
        let mut emitted = Vec::new();
        while let Some(rec) = queue.pop() {
            w.seq += 1;
            emitted.push(rec.clone());
            for i in 0..w.members.len() {
                for p in w.members[i].on_record(&rec, &mut r) {
                    queue.push(record(w.seq, &w.member_keys[i], p));
                    w.seq += 1;
                }
            }
        }
        for rec in &emitted {
            revived.on_record(rec);
        }
        assert_eq!(revived.outcome(&id), Some(Outcome::Match));
    }
}
