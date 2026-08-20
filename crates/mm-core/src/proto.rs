// Sans-IO protocol core

use crate::field::{open, Fp, P};
use crate::paillier::{Ciphertext, PublicKey, RandomiserPool, SecretKey};
use num_bigint::{BigUint, RandBigInt};
use rand::Rng;

pub const N_COMMITTEE: usize = 3;

// Statistical hiding margin for the additive noise in the cross terms
pub const SIGMA: u64 = 80;
pub const NOISE_BITS: u64 = 255 + SIGMA;

// Unordered committee pairs, with the balanced computer/decrypter assignment
pub fn pair_roles(n: usize) -> Vec<PairRole> {
    let mut v = Vec::new();
    for i in 0..n {
        for j in (i + 1)..n {
            let (computer, decrypter) = if (i + j) % 2 == 0 { (j, i) } else { (i, j) };
            v.push(PairRole {
                i,
                j,
                computer,
                decrypter,
            });
        }
    }
    v
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairRole {
    pub i: usize,
    pub j: usize,
    pub computer: usize,
    pub decrypter: usize,
}

impl PairRole {
    pub fn involves(&self, k: usize) -> bool {
        self.i == k || self.j == k
    }
    pub fn other(&self, k: usize) -> usize {
        if self.i == k {
            self.j
        } else {
            self.i
        }
    }
}

#[derive(Clone, Debug)]
pub struct RoundA {
    pub from: usize,
    pub enc_a: Ciphertext,
    pub enc_b: Ciphertext,
    pub d_share: Fp,
    pub e_share: Fp,
}

#[derive(Clone, Debug)]
pub struct RoundB {
    pub from: usize,
    pub to: usize,
    pub cross: Ciphertext,
}

#[derive(Clone, Debug)]
pub struct RoundC {
    pub from: usize,
    pub match_share: Fp,
}

pub struct MemberKeys {
    pub idx: usize,
    pub sk: SecretKey,
    pub peer_pks: Vec<Option<PublicKey>>,
    pub pools: Vec<Option<RandomiserPool>>,
    pub de_owner: bool,
}

// Per-pair state
pub struct PairSession {
    // Triple shares
    pub a: Fp,
    pub b: Fp,
    pub c: Fp,
    // Like-bit shares for this pair
    pub x: Fp,
    pub y: Fp,
    cross_acc: Fp,
    cross_seen: usize,
    reproducible: Option<rand_chacha::ChaCha20Rng>,
}

// Convenience pairing of the two for single-pair use, such as benchmarks
pub struct Member {
    pub keys: MemberKeys,
    pub session: PairSession,
}

impl MemberKeys {
    pub fn new<R: Rng + ?Sized>(
        idx: usize,
        paillier_bits: usize,
        pool_size: usize,
        de_owner: bool,
        rng: &mut R,
    ) -> MemberKeys {
        MemberKeys::from_secret_key(
            idx,
            SecretKey::generate(paillier_bits, rng),
            pool_size,
            de_owner,
            rng,
        )
    }

    pub fn from_secret_key<R: Rng + ?Sized>(
        idx: usize,
        sk: SecretKey,
        pool_size: usize,
        de_owner: bool,
        rng: &mut R,
    ) -> MemberKeys {
        let mut pools: Vec<Option<RandomiserPool>> = (0..N_COMMITTEE).map(|_| None).collect();
        let mut own = RandomiserPool::new(sk.public());
        own.fill(pool_size, rng);
        pools[idx] = Some(own);
        MemberKeys {
            idx,
            sk,
            peer_pks: vec![None; N_COMMITTEE],
            pools,
            de_owner,
        }
    }

    pub fn learn_peer_pk<R: Rng + ?Sized>(
        &mut self,
        peer: usize,
        pk: PublicKey,
        pool_size: usize,
        rng: &mut R,
    ) {
        if peer != self.idx {
            let mut pool = RandomiserPool::new(&pk);
            pool.fill(pool_size, rng);
            self.pools[peer] = Some(pool);
        }
        self.peer_pks[peer] = Some(pk);
    }

    pub fn pool_len(&self, k: usize) -> usize {
        self.pools[k].as_ref().map(|p| p.len()).unwrap_or(0)
    }

    pub fn refill<R: Rng + ?Sized>(&mut self, k: usize, count: usize, rng: &mut R) {
        if let Some(p) = self.pools[k].as_mut() {
            p.fill(count, rng);
        }
    }
}

impl PairSession {
    pub fn new(x_share: Fp, y_share: Fp) -> PairSession {
        PairSession {
            a: Fp::ZERO,
            b: Fp::ZERO,
            c: Fp::ZERO,
            x: x_share,
            y: y_share,
            cross_acc: Fp::ZERO,
            cross_seen: 0,
            reproducible: None,
        }
    }

    // A session whose secret values can be regenerated exactly
    pub fn deterministic(x_share: Fp, y_share: Fp, seed: [u8; 32]) -> PairSession {
        use rand::SeedableRng;
        let mut s = PairSession::new(x_share, y_share);
        s.reproducible = Some(rand_chacha::ChaCha20Rng::from_seed(seed));
        s
    }

    pub fn cross_terms_seen(&self) -> usize {
        self.cross_seen
    }

    pub fn triple_ready(&self) -> bool {
        self.cross_seen == N_COMMITTEE - 1
    }

    // Round A
    pub fn round_a<R: Rng + ?Sized>(&mut self, keys: &mut MemberKeys, rng: &mut R) -> RoundA {
        let (a, b) = match self.reproducible.as_mut() {
            Some(det) => (Fp::random(det), Fp::random(det)),
            None => (Fp::random(rng), Fp::random(rng)),
        };
        self.a = a;
        self.b = b;
        self.c = self.a.mul(self.b);

        let pk = keys.sk.public().clone();
        let own = keys.pools[keys.idx].as_mut().expect("own pool");
        let (r1, r2) = (own.take(), own.take());
        let enc_a = pk.encrypt_with(&BigUint::from(self.a.0), &r1);
        let enc_b = pk.encrypt_with(&BigUint::from(self.b.0), &r2);

        RoundA {
            from: keys.idx,
            enc_a,
            enc_b,
            d_share: self.x.sub(self.a),
            e_share: self.y.sub(self.b),
        }
    }

    // Round B
    pub fn compute_cross<R: Rng + ?Sized>(
        &mut self,
        keys: &mut MemberKeys,
        peer: usize,
        peer_a: &RoundA,
        rng: &mut R,
    ) -> RoundB {
        debug_assert_eq!(peer_a.from, peer);
        let pk = keys.peer_pks[peer].clone().expect("peer paillier pk");

        let noise = match self.reproducible.as_mut() {
            Some(det) => det.gen_biguint(NOISE_BITS),
            None => rng.gen_biguint(NOISE_BITS),
        };
        let noise_mod = Fp::from_u128(bytes_to_u128_mod(&noise));
        self.cross_acc = self.cross_acc.add(noise_mod.neg());
        self.cross_seen += 1;

        let t1 = pk.mul_scalar(&peer_a.enc_a, &BigUint::from(self.b.0));
        let t2 = pk.mul_scalar(&peer_a.enc_b, &BigUint::from(self.a.0));
        let mut ct = pk.add(&t1, &t2);
        let rn = keys.pools[peer].as_mut().expect("peer pool").take();
        ct = pk.add(&ct, &pk.encrypt_with(&noise, &rn));

        RoundB {
            from: keys.idx,
            to: peer,
            cross: ct,
        }
    }

    /// Round B - decrypter side.
    pub fn absorb_cross(&mut self, keys: &MemberKeys, msg: &RoundB) {
        debug_assert_eq!(msg.to, keys.idx);
        let t = keys.sk.decrypt(&msg.cross);
        self.cross_acc = self.cross_acc.add(Fp::from_u128(bytes_to_u128_mod(&t)));
        self.cross_seen += 1;
    }

    pub fn finalise_triple(&mut self) {
        assert_eq!(self.cross_seen, N_COMMITTEE - 1, "missing cross terms");
        self.c = self.c.add(self.cross_acc);
    }

    /// ROUND C. match_share_i = c_i + d*b_i + e*a_i + [d*e if owner]
    pub fn match_share(&self, keys: &MemberKeys, d: Fp, e: Fp) -> RoundC {
        let mut s = self.c.add(d.mul(self.b)).add(e.mul(self.a));
        if keys.de_owner {
            s = s.add(d.mul(e));
        }
        RoundC {
            from: keys.idx,
            match_share: s,
        }
    }
}

impl Member {
    pub fn new<R: Rng + ?Sized>(
        idx: usize,
        paillier_bits: usize,
        pool_size: usize,
        de_owner: bool,
        rng: &mut R,
    ) -> Member {
        Member {
            keys: MemberKeys::new(idx, paillier_bits, pool_size, de_owner, rng),
            session: PairSession::new(Fp::ZERO, Fp::ZERO),
        }
    }

    pub fn learn_peer_pk<R: Rng + ?Sized>(
        &mut self,
        peer: usize,
        pk: PublicKey,
        pool_size: usize,
        rng: &mut R,
    ) {
        self.keys.learn_peer_pk(peer, pk, pool_size, rng);
    }

    pub fn begin_pair(&mut self, x_share: Fp, y_share: Fp) {
        self.session = PairSession::new(x_share, y_share);
    }

    pub fn round_a<R: Rng + ?Sized>(&mut self, rng: &mut R) -> RoundA {
        self.session.round_a(&mut self.keys, rng)
    }

    pub fn compute_cross<R: Rng + ?Sized>(
        &mut self,
        peer: usize,
        peer_a: &RoundA,
        rng: &mut R,
    ) -> RoundB {
        self.session
            .compute_cross(&mut self.keys, peer, peer_a, rng)
    }

    pub fn absorb_cross(&mut self, msg: &RoundB) {
        self.session.absorb_cross(&self.keys, msg);
    }

    pub fn finalise_triple(&mut self) {
        self.session.finalise_triple();
    }

    pub fn match_share(&self, d: Fp, e: Fp) -> RoundC {
        self.session.match_share(&self.keys, d, e)
    }

    pub fn a(&self) -> Fp {
        self.session.a
    }
    pub fn b(&self) -> Fp {
        self.session.b
    }
    pub fn c(&self) -> Fp {
        self.session.c
    }
}

fn bytes_to_u128_mod(v: &BigUint) -> u128 {
    let bytes = v.to_bytes_le();
    let mut acc: u128 = 0;
    let mut shift_state: u128 = 1;
    for chunk in bytes.chunks(8) {
        let mut limb: u128 = 0;
        for (k, byte) in chunk.iter().enumerate() {
            limb |= (*byte as u128) << (8 * k);
        }
        acc = Fp::from_u128(acc)
            .add(Fp::from_u128(limb).mul(Fp(shift_state)))
            .0;
        shift_state = Fp(shift_state).mul(Fp(1u128 << 64)).0;
    }
    acc % P
}

pub fn open_de(msgs: &[RoundA]) -> (Fp, Fp) {
    let d = open(&msgs.iter().map(|m| m.d_share).collect::<Vec<_>>());
    let e = open(&msgs.iter().map(|m| m.e_share).collect::<Vec<_>>());
    (d, e)
}

pub fn reconstruct_match(shares: &[RoundC]) -> Fp {
    open(&shares.iter().map(|s| s.match_share).collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::share;
    use rand::SeedableRng;

    #[test]
    fn roles_are_balanced_for_three() {
        let roles = pair_roles(3);
        assert_eq!(roles.len(), 3);
        for k in 0..3 {
            assert_eq!(roles.iter().filter(|r| r.computer == k).count(), 1);
            assert_eq!(roles.iter().filter(|r| r.decrypter == k).count(), 1);
        }
    }

    #[test]
    fn biguint_reduction_matches_bigint() {
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(5);
        let p = BigUint::from(P);
        for _ in 0..500 {
            let v = rng.gen_biguint(NOISE_BITS);
            assert_eq!(BigUint::from(bytes_to_u128_mod(&v)), &v % &p);
        }
    }

    fn run_pair(x: u128, y: u128, seed: u64) -> u128 {
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(seed);
        let mut members: Vec<Member> = (0..N_COMMITTEE)
            .map(|i| Member::new(i, 1024, 4, i == 0, &mut rng))
            .collect();
        let pks: Vec<PublicKey> = members.iter().map(|m| m.keys.sk.public().clone()).collect();
        for m in members.iter_mut() {
            for (j, pk) in pks.iter().enumerate() {
                m.learn_peer_pk(j, pk.clone(), 4, &mut rng);
            }
        }

        let xs = share(Fp(x), N_COMMITTEE, &mut rng);
        let ys = share(Fp(y), N_COMMITTEE, &mut rng);
        for (i, m) in members.iter_mut().enumerate() {
            m.begin_pair(xs[i], ys[i]);
        }

        let a_msgs: Vec<RoundA> = members.iter_mut().map(|m| m.round_a(&mut rng)).collect();
        let (d, e) = open_de(&a_msgs);

        let roles = pair_roles(N_COMMITTEE);
        let mut b_msgs = Vec::new();
        for r in &roles {
            let peer = r.decrypter;
            let msg = members[r.computer].compute_cross(peer, &a_msgs[peer], &mut rng);
            b_msgs.push(msg);
        }
        for msg in &b_msgs {
            members[msg.to].absorb_cross(msg);
        }
        for m in members.iter_mut() {
            m.finalise_triple();
        }

        let a = open(&members.iter().map(|m| m.a()).collect::<Vec<_>>());
        let b = open(&members.iter().map(|m| m.b()).collect::<Vec<_>>());
        let c = open(&members.iter().map(|m| m.c()).collect::<Vec<_>>());
        assert_eq!(c, a.mul(b), "beaver triple invariant broken");

        let c_msgs: Vec<RoundC> = members.iter().map(|m| m.match_share(d, e)).collect();
        reconstruct_match(&c_msgs).0
    }

    #[test]
    fn a_rebuilt_session_reproduces_its_own_secret_values() {
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(1);
        let mut keys = MemberKeys::new(0, 1024, 8, false, &mut rng);
        let peer_keys = MemberKeys::new(1, 1024, 8, false, &mut rng);
        keys.learn_peer_pk(1, peer_keys.sk.public().clone(), 8, &mut rng);

        let seed = [42u8; 32];
        let (x, y) = (Fp(3), Fp(5));

        let mut first = PairSession::deterministic(x, y, seed);
        let a1 = first.round_a(&mut keys, &mut rng);

        let mut rebuilt = PairSession::deterministic(x, y, seed);
        let a2 = rebuilt.round_a(&mut keys, &mut rng);

        assert_eq!(first.a, rebuilt.a, "a_i must survive a rebuild");
        assert_eq!(first.b, rebuilt.b, "b_i must survive a rebuild");
        assert_eq!(
            a1.d_share, a2.d_share,
            "d_i is already on the board and cannot change"
        );
        assert_eq!(a1.e_share, a2.e_share);

        let mut peer_keys_1 = MemberKeys::new(1, 1024, 8, false, &mut rng);
        peer_keys_1.learn_peer_pk(0, keys.sk.public().clone(), 8, &mut rng);
        let peer_a =
            PairSession::deterministic(y, x, [7u8; 32]).round_a(&mut peer_keys_1, &mut rng);

        let cross_once = |rng: &mut rand_chacha::ChaCha20Rng| {
            let mut k = MemberKeys::new(0, 1024, 8, false, rng);
            k.learn_peer_pk(1, peer_keys_1.sk.public().clone(), 8, rng);
            let mut s = PairSession::deterministic(x, y, seed);
            s.round_a(&mut k, rng);
            s.compute_cross(&mut k, 1, &peer_a, rng);
            s.cross_acc
        };
        let c1 = cross_once(&mut rand_chacha::ChaCha20Rng::seed_from_u64(2));
        let c2 = cross_once(&mut rand_chacha::ChaCha20Rng::seed_from_u64(9));
        assert_eq!(
            c1, c2,
            "our half of the cross term must not move across a rebuild"
        );
    }

    #[test]
    fn different_pairs_get_independent_triples() {
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(2);
        let mut keys = MemberKeys::new(0, 1024, 8, false, &mut rng);
        let mut one = PairSession::deterministic(Fp(1), Fp(1), [1u8; 32]);
        let mut two = PairSession::deterministic(Fp(1), Fp(1), [2u8; 32]);
        one.round_a(&mut keys, &mut rng);
        two.round_a(&mut keys, &mut rng);
        assert_ne!(one.a, two.a, "a triple must never be reused across pairs");
        assert_ne!(one.b, two.b);
    }

    #[test]
    fn all_four_like_combinations() {
        assert_eq!(run_pair(1, 1, 100), 1);
        assert_eq!(run_pair(1, 0, 101), 0);
        assert_eq!(run_pair(0, 1, 102), 0);
        assert_eq!(run_pair(0, 0, 103), 0);
    }

    #[test]
    fn random_products_not_just_bits() {
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(77);
        for k in 0..6 {
            let x = Fp::random(&mut rng);
            let y = Fp::random(&mut rng);
            assert_eq!(run_pair(x.0, y.0, 200 + k), x.mul(y).0);
        }
    }
}
