// The committee member driver

use crate::identity::{de_owner, CommitteeIdentity};
use mm_core::field::Fp;
use mm_core::paillier::{Ciphertext, PublicKey};
use mm_core::proto::{self, MemberKeys, PairSession, RoundA, RoundB};
use mm_wire::envelope::BoardRecord;
use mm_wire::ids::{Epoch, MemberIdx, PairId, Role};
use mm_wire::payload::{
    MatchShare, PaillierCt, Payload, Scalar, TripleRoundA, TripleRoundB, COMMITTEE_SIZE,
};
use mm_wire::seal::{open_scalar, seal_scalar, SealContext};
use num_bigint::BigUint;
use rand::{CryptoRng, RngCore};
use std::collections::{BTreeMap, HashMap};

pub fn fp_to_scalar(v: Fp) -> Scalar {
    Scalar(v.to_bytes())
}

pub fn scalar_to_fp(s: &Scalar) -> Fp {
    Fp::from_bytes(&s.0)
}

pub fn ct_to_wire(c: &Ciphertext, paillier_bytes: usize) -> PaillierCt {
    let mut out = vec![0u8; 2 * paillier_bytes];
    let raw = c.0.to_bytes_be();
    out[2 * paillier_bytes - raw.len()..].copy_from_slice(&raw);
    PaillierCt(out)
}

pub fn wire_to_ct(c: &PaillierCt) -> Ciphertext {
    Ciphertext(BigUint::from_bytes_be(&c.0))
}

struct RosterEntry {
    // Epoch signing key
    signing_pk: [u8; 32],
    #[allow(dead_code)]
    paillier_pk: PublicKey,
    // Where a user seals its like shares
    #[allow(dead_code)]
    hpke_pk: [u8; 32],
    ticket: [u8; 32],
}

struct Submission {
    reply_pk: [u8; 32],
    share: Fp,
}

struct PairState {
    subs: BTreeMap<u8, Submission>,
    session: Option<PairSession>,
    round_a: Vec<Option<RoundA>>,
    posted_a: bool,
    computed_cross: bool,
    computed_cross_posted: bool,
    absorbed_cross: bool,
    // A cross term that arrived before we had a session to absorb it into
    pending_cross: Option<RoundB>,
    posted_c: bool,
}

impl PairState {
    fn new() -> PairState {
        PairState {
            subs: BTreeMap::new(),
            session: None,
            round_a: (0..COMMITTEE_SIZE).map(|_| None).collect(),
            posted_a: false,
            computed_cross: false,
            computed_cross_posted: false,
            absorbed_cross: false,
            pending_cross: None,
            posted_c: false,
        }
    }

    fn both_submitted(&self) -> bool {
        self.subs.len() == 2
    }

    fn all_round_a(&self) -> bool {
        self.round_a.iter().all(|r| r.is_some())
    }
}

// How far one pair has got
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum PairStage {
    AwaitingSubmissions,
    RoundA,
    RoundB,
    Done,
}

fn role_key(r: Role) -> u8 {
    match r {
        Role::X => 0,
        Role::Y => 1,
    }
}

pub struct MemberEngine {
    epoch: Epoch,
    idx: usize,
    committee: CommitteeIdentity,
    keys: MemberKeys,
    roster: BTreeMap<u8, RosterEntry>,
    pairs: HashMap<PairId, PairState>,
    paillier_bytes: usize,
    pool_size: usize,
    replaying: bool,
}

impl MemberEngine {
    pub fn new<R: RngCore + CryptoRng>(
        committee: CommitteeIdentity,
        paillier_bytes: usize,
        pool_size: usize,
        rng: &mut R,
    ) -> MemberEngine {
        let idx = committee.member.as_usize();
        let epoch = committee.epoch;
        let keys =
            MemberKeys::from_secret_key(idx, committee.paillier().clone(), pool_size, false, rng);
        MemberEngine {
            epoch,
            idx,
            committee,
            keys,
            roster: BTreeMap::new(),
            pairs: HashMap::new(),
            paillier_bytes,
            pool_size,
            replaying: false,
        }
    }

    // Absorb without acting
    pub fn begin_replay(&mut self) {
        self.replaying = true;
    }

    // Resume acting, and do whatever the replayed history now calls for
    pub fn end_replay<R: RngCore + CryptoRng>(&mut self, rng: &mut R) -> Vec<Payload> {
        self.replaying = false;
        self.sweep(rng)
    }

    pub fn member(&self) -> MemberIdx {
        MemberIdx(self.idx as u8)
    }

    pub fn roster_complete(&self) -> bool {
        self.roster.len() == COMMITTEE_SIZE
    }

    pub fn roster_size(&self) -> usize {
        self.roster.len()
    }

    // Pairs this member has state for, whether or not they are finished
    pub fn pairs_tracked(&self) -> usize {
        self.pairs.len()
    }

    // Pairs whose match share this member has already published
    pub fn pairs_completed(&self) -> usize {
        self.pairs.values().filter(|p| p.posted_c).count()
    }

    // Per-pair progress, newest activity first
    pub fn pair_progress(&self) -> Vec<(PairId, PairStage)> {
        let mut v: Vec<(PairId, PairStage)> = self
            .pairs
            .iter()
            .map(|(id, p)| {
                let stage = if p.posted_c {
                    PairStage::Done
                } else if p.computed_cross || p.absorbed_cross {
                    PairStage::RoundB
                } else if p.posted_a {
                    PairStage::RoundA
                } else {
                    PairStage::AwaitingSubmissions
                };
                (*id, stage)
            })
            .collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v
    }

    // The epoch signing key
    pub fn signing_key(&self) -> &ed25519_dalek::SigningKey {
        self.committee.signing_key()
    }

    pub fn epoch(&self) -> Epoch {
        self.epoch
    }

    pub fn is_de_owner(&self) -> bool {
        self.keys.de_owner
    }

    pub fn announcement(&self) -> Payload {
        self.committee.announcement()
    }

    // Consume one verified board record
    pub fn on_record<R: RngCore + CryptoRng>(
        &mut self,
        rec: &BoardRecord,
        rng: &mut R,
    ) -> Vec<Payload> {
        if rec.post.payload.epoch().map_or(false, |e| e != self.epoch) {
            return Vec::new();
        }
        match &rec.post.payload {
            Payload::CommitteeKeys(k) => {
                self.absorb_roster(k.member, rec.post.author, k, rng);
                self.sweep(rng)
            }
            Payload::LikeSubmission(l) => {
                self.absorb_like(l);
                self.sweep(rng)
            }
            Payload::TripleRoundA(a) => {
                if self.author_is(a.member, &rec.post.author) {
                    self.absorb_round_a(a);
                    if a.member == self.member() {
                        if let Some(p) = self.pairs.get_mut(&a.pair_id) {
                            p.posted_a = true;
                        }
                    }
                }
                self.sweep(rng)
            }
            Payload::TripleRoundB(b) => {
                if b.to.as_usize() == self.idx && self.author_is(b.from, &rec.post.author) {
                    self.absorb_round_b(b);
                } else if b.from == self.member() && self.author_is(b.from, &rec.post.author) {
                    // Our own cross term, replayed
                    if let Some(p) = self.pairs.get_mut(&b.pair_id) {
                        p.computed_cross_posted = true;
                    }
                }
                self.sweep(rng)
            }
            Payload::MatchShare(ms) => {
                if ms.member == self.member() && self.author_is(ms.member, &rec.post.author) {
                    if let Some(p) = self.pairs.get_mut(&ms.pair_id) {
                        p.posted_c = true;
                    }
                }
                self.sweep(rng)
            }
            _ => Vec::new(),
        }
    }

    fn author_is(&self, claimed: MemberIdx, author: &[u8; 32]) -> bool {
        self.roster
            .get(&claimed.0)
            .map_or(false, |e| &e.signing_pk == author)
    }

    fn absorb_roster<R: RngCore + CryptoRng>(
        &mut self,
        member: MemberIdx,
        author: [u8; 32],
        k: &mm_wire::payload::CommitteeKeys,
        rng: &mut R,
    ) {
        if self.roster.contains_key(&member.0) {
            return;
        }
        let n = BigUint::from_bytes_be(&k.paillier_pk.0);
        let pk = PublicKey { nn: &n * &n, n };

        self.keys
            .learn_peer_pk(member.as_usize(), pk.clone(), self.pool_size, rng);
        self.roster.insert(
            member.0,
            RosterEntry {
                signing_pk: author,
                paillier_pk: pk,
                hpke_pk: k.hpke_pk,
                ticket: k.ticket,
            },
        );

        if self.roster_complete() {
            let tickets: Vec<(MemberIdx, [u8; 32])> = self
                .roster
                .iter()
                .map(|(m, e)| (MemberIdx(*m), e.ticket))
                .collect();
            self.keys.de_owner = de_owner(&tickets) == Some(self.member());
        }
    }

    fn absorb_like(&mut self, l: &mm_wire::payload::LikeSubmission) {
        let state = self.pairs.entry(l.pair_id).or_insert_with(PairState::new);
        if state.subs.contains_key(&role_key(l.role)) {
            return;
        }
        let ctx = SealContext::LikeShare {
            epoch: self.epoch,
            pair_id: l.pair_id,
            role: l.role,
            member: MemberIdx(self.idx as u8),
        };
        let Some(sealed) = l.shares.get(self.idx) else {
            return;
        };
        // A share we cannot open is a submission we cannot serve. Dropping it silently is right
        let Ok(raw) = open_scalar(self.committee.hpke(), ctx, sealed) else {
            return;
        };

        state.subs.insert(
            role_key(l.role),
            Submission {
                reply_pk: l.reply_pk,
                share: Fp::from_bytes(&raw),
            },
        );
    }

    fn absorb_round_a(&mut self, a: &TripleRoundA) {
        let state = self.pairs.entry(a.pair_id).or_insert_with(PairState::new);
        let slot = a.member.as_usize();
        if slot >= COMMITTEE_SIZE || state.round_a[slot].is_some() {
            return;
        }
        state.round_a[slot] = Some(RoundA {
            from: slot,
            enc_a: wire_to_ct(&a.enc_a),
            enc_b: wire_to_ct(&a.enc_b),
            d_share: scalar_to_fp(&a.d_share),
            e_share: scalar_to_fp(&a.e_share),
        });
    }

    fn absorb_round_b(&mut self, b: &TripleRoundB) {
        let msg = RoundB {
            from: b.from.as_usize(),
            to: b.to.as_usize(),
            cross: wire_to_ct(&b.cross),
        };
        let keys = &self.keys;
        let state = self.pairs.entry(b.pair_id).or_insert_with(PairState::new);
        if state.absorbed_cross {
            return;
        }
        match state.session.as_mut() {
            Some(session) => {
                session.absorb_cross(keys, &msg);
                state.absorbed_cross = true;
            }
            None => state.pending_cross = Some(msg),
        }
    }

    // Advance every pair as far as its evidence allows
    fn sweep<R: RngCore + CryptoRng>(&mut self, rng: &mut R) -> Vec<Payload> {
        if self.replaying || !self.roster_complete() {
            return Vec::new();
        }
        let ids: Vec<PairId> = self.pairs.keys().copied().collect();
        let mut out = Vec::new();
        for id in ids {
            self.advance(id, rng, &mut out);
        }
        out
    }

    fn advance<R: RngCore + CryptoRng>(&mut self, id: PairId, rng: &mut R, out: &mut Vec<Payload>) {
        // Round A - both likes are in, so mask them and publish the triple shares
        let needs_session = {
            let s = &self.pairs[&id];
            s.both_submitted() && s.session.is_none()
        };
        if needs_session {
            let (x, y) = {
                let s = &self.pairs[&id];
                (s.subs[&0].share, s.subs[&1].share)
            };
            let mut session = PairSession::deterministic(x, y, self.committee.pair_seed(&id));
            let msg = session.round_a(&mut self.keys, rng);
            let wire = TripleRoundA {
                epoch: self.epoch,
                pair_id: id,
                member: self.member(),
                enc_a: ct_to_wire(&msg.enc_a, self.paillier_bytes),
                enc_b: ct_to_wire(&msg.enc_b, self.paillier_bytes),
                d_share: fp_to_scalar(msg.d_share),
                e_share: fp_to_scalar(msg.e_share),
            };
            let s = self.pairs.get_mut(&id).expect("pair exists");
            // Never overwrite what came off the board
            if s.round_a[self.idx].is_none() {
                s.round_a[self.idx] = Some(msg);
            }
            s.session = Some(session);
            // Anything that arrived before we had somewhere to put it
            if let Some(msg) = s.pending_cross.take() {
                if !s.absorbed_cross {
                    s.session
                        .as_mut()
                        .expect("just set")
                        .absorb_cross(&self.keys, &msg);
                    s.absorbed_cross = true;
                }
            }
            if !s.posted_a {
                s.posted_a = true;
                out.push(Payload::TripleRoundA(wire));
            }
        }

        // Round B - We owe exactly one peer a combined cross-term ciphertext, and we need only that peer's round A to build it
        let cross_target = proto::pair_roles(COMMITTEE_SIZE)
            .into_iter()
            .find(|r| r.computer == self.idx)
            .map(|r| r.other(self.idx));
        if let Some(peer) = cross_target {
            let ready = {
                let s = &self.pairs[&id];
                s.session.is_some() && !s.computed_cross && s.round_a[peer].is_some()
            };
            if ready {
                let peer_a = {
                    let s = &self.pairs[&id];
                    clone_round_a(s.round_a[peer].as_ref().expect("checked"))
                };
                let mut session = self
                    .pairs
                    .get_mut(&id)
                    .and_then(|s| s.session.take())
                    .expect("session");
                let msg = session.compute_cross(&mut self.keys, peer, &peer_a, rng);
                let s = self.pairs.get_mut(&id).expect("pair exists");
                s.session = Some(session);
                s.computed_cross = true;
                let already_posted = s.computed_cross_posted;
                s.computed_cross_posted = true;
                if !already_posted {
                    out.push(Payload::TripleRoundB(TripleRoundB {
                        epoch: self.epoch,
                        pair_id: id,
                        from: self.member(),
                        to: MemberIdx(peer as u8),
                        cross: ct_to_wire(&msg.cross, self.paillier_bytes),
                    }));
                }
            }
        }

        // Round C - Both cross terms held and every di and ei on the board
        let ready_for_c = {
            let s = &self.pairs[&id];
            s.computed_cross && s.absorbed_cross && s.all_round_a() && !s.posted_c
        };
        if ready_for_c {
            let (d, e) = {
                let s = &self.pairs[&id];
                let msgs: Vec<&RoundA> = s.round_a.iter().map(|r| r.as_ref().unwrap()).collect();
                let d = msgs.iter().fold(Fp::ZERO, |acc, m| acc.add(m.d_share));
                let e = msgs.iter().fold(Fp::ZERO, |acc, m| acc.add(m.e_share));
                (d, e)
            };
            let (reply_x, reply_y) = {
                let s = &self.pairs[&id];
                (s.subs[&0].reply_pk, s.subs[&1].reply_pk)
            };

            let s = self.pairs.get_mut(&id).expect("pair exists");
            let session = s.session.as_mut().expect("session");
            session.finalise_triple();
            let share = session.match_share(&self.keys, d, e);
            let bytes = fp_to_scalar(share.match_share).0;

            let seal_for = |role: Role, pk: &[u8; 32], rng: &mut R| {
                seal_scalar(
                    pk,
                    SealContext::MatchShare {
                        epoch: self.epoch,
                        pair_id: id,
                        member: MemberIdx(self.idx as u8),
                        role,
                    },
                    &bytes,
                    rng,
                )
            };
            let (Ok(for_x), Ok(for_y)) = (
                seal_for(Role::X, &reply_x, rng),
                seal_for(Role::Y, &reply_y, rng),
            ) else {
                return;
            };

            self.pairs.get_mut(&id).expect("pair exists").posted_c = true;
            out.push(Payload::MatchShare(MatchShare {
                epoch: self.epoch,
                pair_id: id,
                member: MemberIdx(self.idx as u8),
                sealed_for_x: for_x,
                sealed_for_y: for_y,
            }));
        }
    }
}

fn clone_round_a(a: &RoundA) -> RoundA {
    RoundA {
        from: a.from,
        enc_a: a.enc_a.clone(),
        enc_b: a.enc_b.clone(),
        d_share: a.d_share,
        e_share: a.e_share,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::{Identity, Peer};
    use ed25519_dalek::SigningKey;
    use mm_wire::envelope::{ChainHash, SignedPost};
    use mm_wire::ids::PairScope;
    use mm_wire::payload::{LikeSubmission, SealedBox};
    use mm_wire::seal::seal_scalar;
    use rand::SeedableRng;

    const BITS: usize = 1024;
    const PB: usize = BITS / 8;

    fn rng() -> rand_chacha::ChaCha20Rng {
        rand_chacha::ChaCha20Rng::seed_from_u64(4242)
    }

    fn record(seq: u64, sk: &SigningKey, payload: Payload) -> BoardRecord {
        BoardRecord::append(
            &ChainHash::genesis(),
            seq,
            1_700_000_000_000,
            SignedPost::sign(sk, payload),
        )
    }

    struct Harness {
        engines: Vec<MemberEngine>,
        signers: Vec<SigningKey>,
        seq: u64,
        // Everything that reached the board, for replaying into a restarted member
        log: Vec<(usize, Payload)>,
    }

    impl Harness {
        fn new<R: RngCore + CryptoRng>(rng: &mut R) -> Harness {
            let mut engines = Vec::new();
            let mut signers = Vec::new();
            for i in 0..COMMITTEE_SIZE {
                let id = Identity::from_master(&[0xC0 + i as u8; 32]);
                let c = CommitteeIdentity::generate(&id, Epoch(1), MemberIdx(i as u8), BITS, rng);
                signers.push(c.signing_key().clone());
                engines.push(MemberEngine::new(c, PB, 16, rng));
            }
            Harness {
                engines,
                signers,
                seq: 0,
                log: Vec::new(),
            }
        }

        fn broadcast<R: RngCore + CryptoRng>(
            &mut self,
            author: usize,
            payload: Payload,
            rng: &mut R,
        ) -> Vec<(usize, Payload)> {
            let mut queue = vec![(author, payload)];
            let mut all = Vec::new();
            while let Some((from, p)) = queue.pop() {
                let rec = record(self.seq, &self.signers[from], p.clone());
                self.seq += 1;
                self.log.push((from, p.clone()));
                all.push((from, p));
                for i in 0..self.engines.len() {
                    for out in self.engines[i].on_record(&rec, rng) {
                        queue.push((i, out));
                    }
                }
            }
            all
        }

        fn announce<R: RngCore + CryptoRng>(&mut self, rng: &mut R) {
            for i in 0..COMMITTEE_SIZE {
                let a = self.engines[i].announcement();
                self.broadcast(i, a, rng);
            }
        }
    }

    // Build a like submission the way a real client will
    fn like_post<R: RngCore + CryptoRng>(
        engines: &[MemberEngine],
        pair_id: PairId,
        role: Role,
        bit: u128,
        reply_pk: [u8; 32],
        rng: &mut R,
    ) -> Payload {
        like_post_at(Epoch(1), engines, pair_id, role, bit, reply_pk, rng)
    }

    fn like_post_at<R: RngCore + CryptoRng>(
        epoch: Epoch,
        engines: &[MemberEngine],
        pair_id: PairId,
        role: Role,
        bit: u128,
        reply_pk: [u8; 32],
        rng: &mut R,
    ) -> Payload {
        let shares = mm_core::field::share(Fp(bit), COMMITTEE_SIZE, rng);
        let sealed: Vec<SealedBox> = (0..COMMITTEE_SIZE)
            .map(|i| {
                seal_scalar(
                    &engines[i].committee.hpke().public_bytes(),
                    SealContext::LikeShare {
                        epoch,
                        pair_id,
                        role,
                        member: MemberIdx(i as u8),
                    },
                    &shares[i].to_bytes(),
                    rng,
                )
                .unwrap()
            })
            .collect();
        Payload::LikeSubmission(LikeSubmission {
            epoch,
            pair_id,
            role,
            shares: sealed,
            reply_pk,
        })
    }

    // Run a full pair and return the reconstructed match bit
    fn run_pair(x: u128, y: u128) -> u128 {
        let mut r = rng();
        let mut h = Harness::new(&mut r);
        h.announce(&mut r);
        assert!(h.engines.iter().all(|e| e.roster_complete()));

        let alice = Identity::from_master(&[0xA1; 32]);
        let bob = Identity::from_master(&[0xB0; 32]);
        let pa = Peer {
            user_id: bob.user_id(),
            signing_pk: bob.verifying_key_bytes(),
            dh_pk: bob.dh_public(),
            sortition_pk: bob.sortition_pk(),
        };
        let pb = Peer {
            user_id: alice.user_id(),
            signing_pk: alice.verifying_key_bytes(),
            dh_pk: alice.dh_public(),
            sortition_pk: alice.sortition_pk(),
        };
        let actx = alice.pair_with(&pa, PairScope::Persistent);
        let bctx = bob.pair_with(&pb, PairScope::Persistent);
        assert_eq!(actx.pair_id, bctx.pair_id);
        let (x_ctx, y_ctx) = if actx.role == Role::X {
            (&actx, &bctx)
        } else {
            (&bctx, &actx)
        };

        let first = like_post(
            &h.engines,
            actx.pair_id,
            Role::X,
            x,
            x_ctx.reply_pk(),
            &mut r,
        );
        let emitted = h.broadcast(0, first, &mut r);
        assert!(
            !emitted
                .iter()
                .any(|(_, p)| matches!(p, Payload::TripleRoundA(_))),
            "one like must not start the protocol"
        );

        let second = like_post(
            &h.engines,
            actx.pair_id,
            Role::Y,
            y,
            y_ctx.reply_pk(),
            &mut r,
        );
        let emitted = h.broadcast(1, second, &mut r);

        let mut total = Fp::ZERO;
        let mut seen = 0;
        for (_, p) in &emitted {
            if let Payload::MatchShare(ms) = p {
                let raw = mm_wire::seal::open_scalar(
                    &x_ctx.reply,
                    SealContext::MatchShare {
                        epoch: Epoch(1),
                        pair_id: ms.pair_id,
                        member: ms.member,
                        role: Role::X,
                    },
                    &ms.sealed_for_x,
                )
                .expect("the X user must be able to open every share");
                total = total.add(Fp::from_bytes(&raw));
                seen += 1;
            }
        }
        assert_eq!(seen, COMMITTEE_SIZE, "every member must publish a share");
        total.0
    }

    #[test]
    fn ciphertexts_round_trip_at_fixed_width() {
        let c = Ciphertext(BigUint::from(12345u64));
        let w = ct_to_wire(&c, PB);
        assert_eq!(w.0.len(), 2 * PB, "must be zero-padded to full width");
        assert_eq!(wire_to_ct(&w), c);
    }

    #[test]
    fn scalars_round_trip() {
        let v = Fp::from_u128(987654321);
        assert_eq!(scalar_to_fp(&fp_to_scalar(v)), v);
    }

    #[test]
    fn the_roster_assembles_and_pins_exactly_one_de_owner() {
        let mut r = rng();
        let mut h = Harness::new(&mut r);
        assert!(!h.engines[0].roster_complete());
        h.announce(&mut r);

        assert!(h.engines.iter().all(|e| e.roster_complete()));
        let owners = h.engines.iter().filter(|e| e.is_de_owner()).count();
        assert_eq!(
            owners, 1,
            "zero or two owners would silently corrupt the result"
        );
    }

    #[test]
    fn nothing_happens_before_the_roster_is_complete() {
        let mut r = rng();
        let mut h = Harness::new(&mut r);
        let a = h.engines[0].announcement();
        h.broadcast(0, a, &mut r);

        let p = like_post(&h.engines, PairId([1u8; 32]), Role::X, 1, [3u8; 32], &mut r);
        let out = h.broadcast(0, p, &mut r);
        assert!(!out
            .iter()
            .any(|(_, p)| matches!(p, Payload::TripleRoundA(_))));
    }

    #[test]
    fn posts_for_another_epoch_are_ignored() {
        let mut r = rng();
        let mut h = Harness::new(&mut r);
        h.announce(&mut r);

        let mut p = like_post(&h.engines, PairId([1u8; 32]), Role::X, 1, [3u8; 32], &mut r);
        if let Payload::LikeSubmission(ref mut l) = p {
            l.epoch = Epoch(99);
        }
        let rec = record(100, &h.signers[0], p);
        assert!(h.engines[0].on_record(&rec, &mut r).is_empty());
    }

    #[test]
    fn a_round_a_post_from_the_wrong_key_is_ignored() {
        let mut r = rng();
        let mut h = Harness::new(&mut r);
        h.announce(&mut r);

        let forged = Payload::TripleRoundA(TripleRoundA {
            epoch: Epoch(1),
            pair_id: PairId([7u8; 32]),
            member: MemberIdx(1),
            enc_a: PaillierCt(vec![0u8; 2 * PB]),
            enc_b: PaillierCt(vec![0u8; 2 * PB]),
            d_share: Scalar([1u8; 16]),
            e_share: Scalar([2u8; 16]),
        });
        let outsider = SigningKey::from_bytes(&[0xEE; 32]);
        let rec = record(50, &outsider, forged);
        h.engines[0].on_record(&rec, &mut r);

        assert!(
            h.engines[0].pairs.get(&PairId([7u8; 32])).is_none(),
            "the board proves someone signed it; only the roster says who"
        );
    }

    #[test]
    fn a_second_submission_for_the_same_role_is_ignored() {
        let mut r = rng();
        let mut h = Harness::new(&mut r);
        h.announce(&mut r);
        let pair = PairId([9u8; 32]);

        let first = like_post(&h.engines, pair, Role::X, 1, [3u8; 32], &mut r);
        h.broadcast(0, first, &mut r);
        let shadow = like_post(&h.engines, pair, Role::X, 0, [4u8; 32], &mut r);
        h.broadcast(0, shadow, &mut r);

        let state = h.engines[0].pairs.get(&pair).expect("pair tracked");
        assert_eq!(state.subs.len(), 1);
        assert_eq!(
            state.subs[&0].reply_pk, [3u8; 32],
            "the first submission wins"
        );
    }

    #[test]
    fn replaying_the_log_produces_no_extra_posts() {
        let mut r = rng();
        let mut h = Harness::new(&mut r);
        h.announce(&mut r);
        let pair = PairId([5u8; 32]);

        let p = like_post(&h.engines, pair, Role::X, 1, [3u8; 32], &mut r);
        let rec = record(60, &h.signers[0], p);
        h.engines[0].on_record(&rec, &mut r);
        assert!(h.engines[0].on_record(&rec, &mut r).is_empty());
    }

    #[test]
    fn a_late_member_catches_up_by_replaying_history() {
        let mut r = rng();
        let mut h = Harness::new(&mut r);

        let mut history: Vec<BoardRecord> = Vec::new();
        for i in 0..2 {
            let a = h.engines[i].announcement();
            history.push(record(i as u64, &h.signers[i], a));
        }
        let late = &mut h.engines[2];
        let own = record(2, &h.signers[2], late.announcement());
        for rec in history.iter().chain(std::iter::once(&own)) {
            late.on_record(rec, &mut r);
        }
        assert!(
            h.engines[2].roster_complete(),
            "without the replay this stalls at a roster of one and never serves a pair"
        );
    }

    #[test]
    fn pair_progress_advances_through_the_rounds() {
        let mut r = rng();
        let mut h = Harness::new(&mut r);
        h.announce(&mut r);
        assert!(h.engines[0].pair_progress().is_empty());

        let pair = PairId([3u8; 32]);
        let first = like_post(&h.engines, pair, Role::X, 1, [3u8; 32], &mut r);
        h.broadcast(0, first, &mut r);
        assert_eq!(
            h.engines[0].pair_progress(),
            vec![(pair, PairStage::AwaitingSubmissions)],
            "one submission is not enough to start"
        );

        let second = like_post(&h.engines, pair, Role::Y, 1, [4u8; 32], &mut r);
        h.broadcast(1, second, &mut r);
        assert_eq!(h.engines[0].pair_progress(), vec![(pair, PairStage::Done)]);
    }

    // A member that restarts mid-epoch must resume, not restart
    #[test]
    fn a_member_that_restarts_resumes_the_pairs_it_was_serving() {
        let mut r = rng();
        let mut h = Harness::new(&mut r);
        h.announce(&mut r);

        let alice = Identity::from_master(&[0xA1; 32]);
        let bob = Identity::from_master(&[0xB0; 32]);
        let pa = Peer {
            user_id: bob.user_id(),
            signing_pk: bob.verifying_key_bytes(),
            dh_pk: bob.dh_public(),
            sortition_pk: bob.sortition_pk(),
        };
        let actx = alice.pair_with(&pa, PairScope::Persistent);
        let pair = actx.pair_id;

        // Both likes land, the committee starts work
        let first = like_post(&h.engines, pair, Role::X, 1, [3u8; 32], &mut r);
        h.broadcast(0, first, &mut r);
        let second = like_post(&h.engines, pair, Role::Y, 1, [4u8; 32], &mut r);
        h.broadcast(1, second, &mut r);

        let published = h.engines[2]
            .pairs
            .get(&pair)
            .and_then(|p| p.round_a[2].as_ref())
            .map(|a| (a.d_share, a.e_share))
            .expect("member 2 published its round A");

        let id = Identity::from_master(&[0xC0 + 2u8; 32]);
        let committee = CommitteeIdentity::derive(&id, Epoch(1), MemberIdx(2), BITS);
        let mut revived = MemberEngine::new(committee, PB, 16, &mut r);
        for pk in 0..COMMITTEE_SIZE {
            let a = h.engines[pk].announcement();
            revived.on_record(&record(500 + pk as u64, &h.signers[pk], a), &mut r);
        }

        revived.begin_replay();
        for (seq, (from, payload)) in h.log.iter().enumerate() {
            revived.on_record(
                &record(600 + seq as u64, &h.signers[*from], payload.clone()),
                &mut r,
            );
        }
        let reposts = revived.end_replay(&mut r);

        let rebuilt = revived
            .pairs
            .get(&pair)
            .and_then(|p| p.round_a[2].as_ref())
            .map(|a| (a.d_share, a.e_share))
            .expect("the rebuilt engine holds the pair");
        assert_eq!(
            rebuilt, published,
            "a_i and b_i must survive the restart, or the triple stops being one"
        );
        assert!(
            !reposts
                .iter()
                .any(|p| matches!(p, Payload::TripleRoundA(_))),
            "its round A is already on the board; a second would be waste"
        );
    }

    #[test]
    fn three_members_who_never_overlap_still_finish_a_pair() {
        let mut r = rng();
        let mut h = Harness::new(&mut r);

        let mut log: Vec<(usize, Payload)> = Vec::new();
        for i in 0..COMMITTEE_SIZE {
            log.push((i, h.engines[i].announcement()));
        }
        let pair = PairId([11u8; 32]);
        log.push((
            0,
            like_post(&h.engines, pair, Role::X, 1, [3u8; 32], &mut r),
        ));
        log.push((
            1,
            like_post(&h.engines, pair, Role::Y, 1, [4u8; 32], &mut r),
        ));

        let mut shares = 0;
        for turn in 0..8 {
            let who = turn % COMMITTEE_SIZE;
            let id = Identity::from_master(&[0xC0 + who as u8; 32]);
            let committee = CommitteeIdentity::derive(&id, Epoch(1), MemberIdx(who as u8), BITS);
            let mut engine = MemberEngine::new(committee, PB, 16, &mut r);

            engine.begin_replay();
            for (seq, (from, payload)) in log.iter().enumerate() {
                engine.on_record(
                    &record(seq as u64, &h.signers[*from], payload.clone()),
                    &mut r,
                );
            }
            let emitted = engine.end_replay(&mut r);

            drop(engine);

            for p in emitted {
                if matches!(p, Payload::MatchShare(_)) {
                    shares += 1;
                }
                log.push((who, p));
            }
        }

        assert_eq!(
            shares, COMMITTEE_SIZE,
            "every member published its share without ever meeting another"
        );
    }

    fn triple_after_round_a(
        epoch: Epoch,
        pair: PairId,
        r: &mut rand_chacha::ChaCha20Rng,
    ) -> (Fp, Fp, Scalar) {
        use rand::SeedableRng;
        let ids: Vec<Identity> = (0..COMMITTEE_SIZE)
            .map(|i| Identity::from_master(&[0xC0 + i as u8; 32]))
            .collect();
        let committees: Vec<CommitteeIdentity> = ids
            .iter()
            .enumerate()
            .map(|(i, id)| CommitteeIdentity::derive(id, epoch, MemberIdx(i as u8), BITS))
            .collect();

        let mut share_rng = rand_chacha::ChaCha20Rng::from_seed({
            let mut h = blake3::Hasher::new();
            h.update(&epoch.0.to_le_bytes());
            h.update(&pair.0);
            *h.finalize().as_bytes()
        });

        let submission = |role: Role, bit: u128, sr: &mut rand_chacha::ChaCha20Rng| {
            let parts = mm_core::field::share(Fp(bit), COMMITTEE_SIZE, sr);
            let sealed: Vec<SealedBox> = (0..COMMITTEE_SIZE)
                .map(|i| {
                    seal_scalar(
                        &committees[i].hpke().public_bytes(),
                        SealContext::LikeShare {
                            epoch,
                            pair_id: pair,
                            role,
                            member: MemberIdx(i as u8),
                        },
                        &parts[i].to_bytes(),
                        sr,
                    )
                    .unwrap()
                })
                .collect();
            Payload::LikeSubmission(LikeSubmission {
                epoch,
                pair_id: pair,
                role,
                shares: sealed,
                reply_pk: [7u8; 32],
            })
        };
        let x = submission(Role::X, 1, &mut share_rng);
        let y = submission(Role::Y, 1, &mut share_rng);

        let mut engine = MemberEngine::new(
            CommitteeIdentity::derive(&ids[0], epoch, MemberIdx(0), BITS),
            PB,
            16,
            r,
        );
        for (i, c) in committees.iter().enumerate() {
            engine.on_record(&record(i as u64, c.signing_key(), c.announcement()), r);
        }
        engine.on_record(&record(10, committees[0].signing_key(), x), r);
        let out = engine.on_record(&record(11, committees[1].signing_key(), y), r);

        let session = engine.pairs[&pair].session.as_ref().expect("session built");
        let d = out
            .iter()
            .find_map(|p| match p {
                Payload::TripleRoundA(a) => Some(a.d_share),
                _ => None,
            })
            .expect("round A published");
        (session.a, session.b, d)
    }

    #[test]
    fn a_re_entered_pair_never_reuses_its_triple() {
        let mut r = rng();
        let pair = PairId([21u8; 32]);
        let (a1, b1, d1) = triple_after_round_a(Epoch(1), pair, &mut r);
        let (a2, b2, d2) = triple_after_round_a(Epoch(2), pair, &mut r);

        assert_ne!(a1, a2, "a new epoch must mean a new mask");
        assert_ne!(b1, b2);
        assert_ne!(d1, d2, "identical d values would publish x1 - x2 directly");
    }

    #[test]
    fn a_rebuild_inside_one_epoch_reproduces_the_same_triple() {
        let mut r = rng();
        let pair = PairId([22u8; 32]);
        let (a1, b1, d1) = triple_after_round_a(Epoch(1), pair, &mut r);
        let (a2, b2, d2) = triple_after_round_a(Epoch(1), pair, &mut r);

        assert_eq!(a1, a2, "a restart must not resample a_i");
        assert_eq!(b1, b2);
        assert_eq!(d1, d2, "d_i is already on the board and cannot change");
    }

    #[test]
    fn two_pairs_in_one_epoch_get_independent_triples() {
        let mut r = rng();
        let (a1, b1, _) = triple_after_round_a(Epoch(1), PairId([31u8; 32]), &mut r);
        let (a2, b2, _) = triple_after_round_a(Epoch(1), PairId([32u8; 32]), &mut r);

        assert_ne!(a1, a2, "one triple per pair, never shared");
        assert_ne!(b1, b2);
    }

    #[test]
    fn a_mutual_like_reconstructs_to_one() {
        assert_eq!(run_pair(1, 1), 1);
    }

    #[test]
    fn an_unreciprocated_like_reconstructs_to_zero() {
        assert_eq!(run_pair(1, 0), 0);
        assert_eq!(run_pair(0, 1), 0);
        assert_eq!(run_pair(0, 0), 0);
    }
}
