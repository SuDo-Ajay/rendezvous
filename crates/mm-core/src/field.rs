use rand::Rng;

pub const P: u128 = (1u128 << 127) - 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Fp(pub u128);

impl Fp {
    pub const ZERO: Fp = Fp(0);
    pub const ONE: Fp = Fp(1);

    // Reduce an arbitrary u128 into canonical form
    #[inline]
    pub fn from_u128(v: u128) -> Fp {
        let s = (v & P) + (v >> 127);
        Fp(if s >= P { s - P } else { s })
    }

    #[inline]
    pub fn add(self, o: Fp) -> Fp {
        let s = self.0 + o.0;
        let s = (s & P) + (s >> 127);
        Fp(if s >= P { s - P } else { s })
    }

    #[inline]
    pub fn neg(self) -> Fp {
        if self.0 == 0 {
            Fp(0)
        } else {
            Fp(P - self.0)
        }
    }

    #[inline]
    pub fn sub(self, o: Fp) -> Fp {
        self.add(o.neg())
    }

    #[inline]
    pub fn mul(self, o: Fp) -> Fp {
        let (hi, lo) = mul_wide(self.0, o.0);
        let h = (hi << 1) | (lo >> 127);
        let l = lo & P;
        let s = h + l;
        let s = (s & P) + (s >> 127);

        Fp(if s >= P { s - P } else { s })
    }

    pub fn random<R: Rng + ?Sized>(rng: &mut R) -> Fp {
        loop {
            let v = rng.gen::<u128>() & P;
            if v < P {
                return Fp(v);
            }
        }
    }

    pub fn to_bytes(self) -> [u8; 16] {
        self.0.to_le_bytes()
    }

    pub fn from_bytes(b: &[u8; 16]) -> Fp {
        Fp::from_u128(u128::from_le_bytes(*b))
    }
}

#[inline]
fn mul_wide(a: u128, b: u128) -> (u128, u128) {
    let (a0, a1) = (a as u64 as u128, a >> 64);
    let (b0, b1) = (b as u64 as u128, b >> 64);
    let p00 = a0 * b0;
    let p01 = a0 * b1;
    let p10 = a1 * b0;
    let p11 = a1 * b1;

    let mid = p01.wrapping_add(p10);
    let carry_mid = if mid < p01 { 1u128 << 64 } else { 0 };

    let lo = p00.wrapping_add(mid << 64);
    let carry_lo = if lo < p00 { 1u128 } else { 0 };

    let hi = p11 + (mid >> 64) + carry_mid + carry_lo;
    (hi, lo)
}

// Additive n of n sharing over Fp
pub fn share<R: Rng + ?Sized>(secret: Fp, n: usize, rng: &mut R) -> Vec<Fp> {
    let mut out: Vec<Fp> = (0..n - 1).map(|_| Fp::random(rng)).collect();
    let sum = out.iter().fold(Fp::ZERO, |acc, s| acc.add(*s));
    out.push(secret.sub(sum));
    out
}

pub fn open(shares: &[Fp]) -> Fp {
    shares.iter().fold(Fp::ZERO, |acc, s| acc.add(*s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    #[test]
    fn field_axioms() {
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(7);
        for _ in 0..20_000 {
            let a = Fp::random(&mut rng);
            let b = Fp::random(&mut rng);
            let c = Fp::random(&mut rng);

            assert!(a.0 < P && b.0 < P);
            assert_eq!(a.add(b), b.add(a));
            assert_eq!(a.mul(b), b.mul(a));
            assert_eq!(a.mul(b.add(c)), a.mul(b).add(a.mul(c)));
            assert_eq!(a.sub(a), Fp::ZERO);
            assert_eq!(a.mul(Fp::ONE), a);
            assert_eq!(a.mul(Fp::ZERO), Fp::ZERO);
        }
    }

    #[test]
    fn mul_matches_bigint() {
        use num_bigint::BigUint;
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(11);
        let p = BigUint::from(P);
        for _ in 0..5_000 {
            let a = Fp::random(&mut rng);
            let b = Fp::random(&mut rng);
            let want = (BigUint::from(a.0) * BigUint::from(b.0)) % &p;
            assert_eq!(BigUint::from(a.mul(b).0), want, "a={} b={}", a.0, b.0);
        }
    }

    #[test]
    fn edge_values() {
        let m = Fp(P - 1);

        assert_eq!(m.add(Fp::ONE), Fp::ZERO);
        assert_eq!(m.mul(m), Fp::ONE);
        assert_eq!(Fp::from_u128(P), Fp::ZERO);
        assert_eq!(Fp::from_u128(u128::MAX), Fp::ONE);
    }

    #[test]
    fn sharing_roundtrip() {
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(3);
        for _ in 0..1000 {
            let s = Fp::random(&mut rng);
            assert_eq!(open(&share(s, 3, &mut rng)), s);
        }
    }
}
