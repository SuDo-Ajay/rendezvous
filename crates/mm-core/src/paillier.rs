use num_bigint::{BigUint, RandBigInt};
use num_integer::Integer;
use num_traits::{One, Zero};
use rand::Rng;

#[derive(Clone, Debug)]
pub struct PublicKey {
    pub n: BigUint,
    pub nn: BigUint,
}

#[derive(Clone, Debug)]
pub struct SecretKey {
    pub pk: PublicKey,
    p: BigUint,
    q: BigUint,
    pp: BigUint,
    qq: BigUint,
    p_m1: BigUint,
    q_m1: BigUint,
    hp: BigUint,
    hq: BigUint,
    q_inv_p: BigUint,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ciphertext(pub BigUint);

pub struct RandomiserPool {
    pk: PublicKey,
    pool: Vec<BigUint>,
}

impl RandomiserPool {
    pub fn new(pk: &PublicKey) -> Self {
        Self {
            pk: pk.clone(),
            pool: Vec::new(),
        }
    }

    pub fn fill<R: Rng + ?Sized>(&mut self, count: usize, rng: &mut R) {
        for _ in 0..count {
            let r = loop {
                let r = rng.gen_biguint_below(&self.pk.n);
                if !r.is_zero() && r.gcd(&self.pk.n).is_one() {
                    break r;
                }
            };
            self.pool.push(r.modpow(&self.pk.n, &self.pk.nn));
        }
    }

    pub fn len(&self) -> usize {
        self.pool.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pool.is_empty()
    }

    // Take a precomputed randomiser
    pub fn take(&mut self) -> BigUint {
        self.pool.pop().expect("randomiser pool exhausted")
    }
}

impl PublicKey {
    pub fn encrypt_with(&self, m: &BigUint, rn: &BigUint) -> Ciphertext {
        let base = (BigUint::one() + m * &self.n) % &self.nn;
        Ciphertext((base * rn) % &self.nn)
    }

    pub fn add(&self, a: &Ciphertext, b: &Ciphertext) -> Ciphertext {
        Ciphertext((&a.0 * &b.0) % &self.nn)
    }

    pub fn mul_scalar(&self, a: &Ciphertext, k: &BigUint) -> Ciphertext {
        Ciphertext(a.0.modpow(k, &self.nn))
    }
}

impl SecretKey {
    pub fn generate<R: Rng + ?Sized>(bits: usize, rng: &mut R) -> SecretKey {
        assert!(bits >= 512 && bits % 2 == 0);
        let half = bits / 2;
        loop {
            let p = gen_prime(half, rng);
            let q = gen_prime(half, rng);
            if p == q {
                continue;
            }
            let n = &p * &q;
            if n.bits() as usize != bits {
                continue;
            }

            let phi = (&p - 1u32) * (&q - 1u32);
            if !n.gcd(&phi).is_one() {
                continue;
            }

            return Self::from_primes(p, q);
        }
    }

    // Rebuild from two primes
    pub fn from_primes(p: BigUint, q: BigUint) -> SecretKey {
        let n = &p * &q;
        let nn = &n * &n;
        let pp = &p * &p;
        let qq = &q * &q;
        let p_m1 = &p - 1u32;
        let q_m1 = &q - 1u32;
        let g = &n + 1u32;

        let hp = mod_inverse(&l_func(&g.modpow(&p_m1, &pp), &p), &p).expect("hp");
        let hq = mod_inverse(&l_func(&g.modpow(&q_m1, &qq), &q), &q).expect("hq");
        let q_inv_p = mod_inverse(&(&q % &p), &p).expect("q^-1 mod p");

        SecretKey {
            pk: PublicKey { n, nn },
            p,
            q,
            pp,
            qq,
            p_m1,
            q_m1,
            hp,
            hq,
            q_inv_p,
        }
    }

    pub fn public(&self) -> &PublicKey {
        &self.pk
    }

    pub fn primes(&self) -> (&BigUint, &BigUint) {
        (&self.p, &self.q)
    }

    // CRT Decryption
    pub fn decrypt(&self, c: &Ciphertext) -> BigUint {
        let mp = (l_func(&c.0.modpow(&self.p_m1, &self.pp), &self.p) * &self.hp) % &self.p;
        let mq = (l_func(&c.0.modpow(&self.q_m1, &self.qq), &self.q) * &self.hq) % &self.q;

        let diff = if mp >= mq {
            (&mp - &mq) % &self.p
        } else {
            (&self.p - ((&mq - &mp) % &self.p)) % &self.p
        };
        let t = (diff * &self.q_inv_p) % &self.p;
        mq + &self.q * t
    }

    #[cfg(test)]
    pub fn decrypt_slow(&self, c: &Ciphertext) -> BigUint {
        let lambda = self.p_m1.lcm(&self.q_m1);
        let mu = mod_inverse(
            &l_func(&c.0.modpow(&lambda, &self.pk.nn), &self.pk.n),
            &self.pk.n,
        )
        .map(|_| ())
        .and(Some(()))
        .map(|_| {
            let g = &self.pk.n + 1u32;
            mod_inverse(
                &l_func(&g.modpow(&lambda, &self.pk.nn), &self.pk.n),
                &self.pk.n,
            )
            .unwrap()
        })
        .unwrap();
        (l_func(&c.0.modpow(&lambda, &self.pk.nn), &self.pk.n) * mu) % &self.pk.n
    }
}

fn l_func(u: &BigUint, d: &BigUint) -> BigUint {
    ((u - 1u32) / d) % d
}

fn mod_inverse(a: &BigUint, m: &BigUint) -> Option<BigUint> {
    use num_bigint::BigInt;
    let eg = BigInt::from(a.clone()).extended_gcd(&BigInt::from(m.clone()));
    if !eg.gcd.is_one() {
        return None;
    }
    let mi = BigInt::from(m.clone());
    Some((((eg.x % &mi) + &mi) % &mi).to_biguint().unwrap())
}

const SMALL_PRIMES: [u32; 54] = [
    2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47, 53, 59, 61, 67, 71, 73, 79, 83, 89, 97,
    101, 103, 107, 109, 113, 127, 131, 137, 139, 149, 151, 157, 163, 167, 173, 179, 181, 191, 193,
    197, 199, 211, 223, 227, 229, 233, 239, 241, 251,
];

fn gen_prime<R: Rng + ?Sized>(bits: usize, rng: &mut R) -> BigUint {
    loop {
        let mut cand = rng.gen_biguint(bits as u64);
        cand.set_bit(bits as u64 - 1, true);
        cand.set_bit(bits as u64 - 2, true);
        cand.set_bit(0, true); // odd

        if SMALL_PRIMES
            .iter()
            .any(|sp| (&cand % BigUint::from(*sp)).is_zero())
        {
            continue;
        }

        if is_probable_prime(&cand, 40, rng) {
            return cand;
        }
    }
}

fn is_probable_prime<R: Rng + ?Sized>(n: &BigUint, rounds: usize, rng: &mut R) -> bool {
    let one = BigUint::one();
    let two = BigUint::from(2u32);
    if *n < two {
        return false;
    }
    let n_m1 = n - &one;
    let mut d = n_m1.clone();
    let mut s = 0u64;
    while d.is_even() {
        d >>= 1;
        s += 1;
    }
    'outer: for _ in 0..rounds {
        let a = rng.gen_biguint_range(&two, &n_m1);
        let mut x = a.modpow(&d, n);
        if x == one || x == n_m1 {
            continue;
        }
        for _ in 0..s - 1 {
            x = x.modpow(&two, n);
            if x == n_m1 {
                continue 'outer;
            }
        }
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    fn small_key() -> SecretKey {
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(42);
        SecretKey::generate(1024, &mut rng)
    }

    #[test]
    fn enc_dec_and_homomorphism() {
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(1);
        let sk = small_key();
        let pk = sk.public().clone();
        let mut pool = RandomiserPool::new(&pk);
        pool.fill(8, &mut rng);

        let m1 = BigUint::from(1234567u64);
        let m2 = BigUint::from(987654321u64);
        let k = BigUint::from(9999u64);

        let c1 = pk.encrypt_with(&m1, &pool.take());
        let c2 = pk.encrypt_with(&m2, &pool.take());

        assert_eq!(sk.decrypt(&c1), m1);
        assert_eq!(sk.decrypt_slow(&c1), m1, "CRT path disagrees with textbook");
        assert_eq!(sk.decrypt(&pk.add(&c1, &c2)), &m1 + &m2);
        assert_eq!(sk.decrypt(&pk.mul_scalar(&c1, &k)), &m1 * &k);

        let k2 = BigUint::from(4242u64);
        let noise = BigUint::from(1u64) << 300;
        let combined = pk.add(
            &pk.add(&pk.mul_scalar(&c1, &k), &pk.mul_scalar(&c2, &k2)),
            &pk.encrypt_with(&noise, &pool.take()),
        );

        assert_eq!(sk.decrypt(&combined), &m1 * &k + &m2 * &k2 + &noise);
    }

    #[test]
    fn a_key_survives_being_persisted_and_rebuilt() {
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(9);
        let sk = small_key();
        let (p, q) = sk.primes();
        let rebuilt = SecretKey::from_primes(p.clone(), q.clone());
        assert_eq!(
            rebuilt.public().n,
            sk.public().n,
            "restart must not change the published key"
        );

        let mut pool = RandomiserPool::new(sk.public());
        pool.fill(1, &mut rng);
        let m = BigUint::from(123456u64);
        let c = sk.public().encrypt_with(&m, &pool.take());

        assert_eq!(
            rebuilt.decrypt(&c),
            m,
            "ciphertexts sent before the restart must still open"
        );
    }

    #[test]
    fn keygen_shape() {
        let sk = small_key();
        assert_eq!(sk.public().n.bits(), 1024);
        assert_eq!(sk.public().nn, &sk.public().n * &sk.public().n);
    }
}
