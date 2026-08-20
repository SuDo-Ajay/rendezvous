use crate::ids::{Epoch, MemberIdx, PairId, Role};
use crate::payload::{SealedBox, PROTOCOL_VERSION};
use hpke::{
    aead::ChaCha20Poly1305, kdf::HkdfSha256, kem::X25519HkdfSha256, Deserializable, Kem as _,
    OpModeR, OpModeS, Serializable,
};
use rand::{CryptoRng, RngCore};

type Kem = X25519HkdfSha256;
type Aead = ChaCha20Poly1305;
type Kdf = HkdfSha256;

// Length of an X25519 encapsulated key
pub const ENC_LEN: usize = 32;
// ChaCha20-Poly1305 tag.
pub const TAG_LEN: usize = 16;

// Which slot a sealed box occupies
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SealContext {
    // A user's like bit share
    LikeShare {
        epoch: Epoch,
        pair_id: PairId,
        // Which user sent this
        role: Role,
        // Which committee member it is for
        member: MemberIdx,
    },

    // A committee member's match share
    MatchShare {
        epoch: Epoch,
        pair_id: PairId,
        // Which committee member computed this
        member: MemberIdx,
        // Which user it is for
        role: Role,
    },
}

impl SealContext {
    // Canonical bytes fed to HPKE as info
    pub fn info(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(64);

        v.extend_from_slice(b"matchmaking.v1 seal");
        v.extend_from_slice(&PROTOCOL_VERSION.to_le_bytes());

        let (dir, epoch, pair, member, role) = match self {
            SealContext::LikeShare {
                epoch,
                pair_id,
                role,
                member,
            } => (0u8, epoch, pair_id, member, role),
            SealContext::MatchShare {
                epoch,
                pair_id,
                member,
                role,
            } => (1u8, epoch, pair_id, member, role),
        };

        v.push(dir);
        v.extend_from_slice(&epoch.0.to_le_bytes());
        v.extend_from_slice(&pair.0);
        v.push(member.0);
        v.push(match role {
            Role::X => 0,
            Role::Y => 1,
        });

        v
    }
}

// An X25519 key pair. Committee members hold one per epoch
#[derive(Clone)]
pub struct KeyPair {
    secret: <Kem as hpke::Kem>::PrivateKey,
    public: [u8; 32],
}

impl KeyPair {
    pub fn generate<R: RngCore + CryptoRng>(rng: &mut R) -> KeyPair {
        let (sk, pk) = Kem::gen_keypair(rng);
        let public = to_32(&pk.to_bytes());
        KeyPair { secret: sk, public }
    }

    // Rebuild from stored secret bytes, for a client restarting
    pub fn from_secret_bytes(bytes: &[u8; 32]) -> Result<KeyPair, SealError> {
        let sk = <Kem as hpke::Kem>::PrivateKey::from_bytes(bytes).map_err(|_| SealError)?;
        let pk = <Kem as hpke::Kem>::sk_to_pk(&sk);

        Ok(KeyPair {
            secret: sk,
            public: to_32(&pk.to_bytes()),
        })
    }

    pub fn public_bytes(&self) -> [u8; 32] {
        self.public
    }

    pub fn secret_bytes(&self) -> [u8; 32] {
        to_32(&self.secret.to_bytes())
    }
}

impl std::fmt::Debug for KeyPair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print the secret
        write!(f, "KeyPair(pk={})", hex::encode(&self.public[..6]))
    }
}

fn to_32(
    g: &hpke::generic_array::GenericArray<u8, impl hpke::generic_array::ArrayLength<u8>>,
) -> [u8; 32] {
    let mut out = [0u8; 32];
    out.copy_from_slice(&g.as_slice()[..32]);

    out
}

// Seal arbitrary bytes to recipient_pk in the given slot
pub fn seal<R: RngCore + CryptoRng>(
    recipient_pk: &[u8; 32],
    ctx: SealContext,
    plaintext: &[u8],
    rng: &mut R,
) -> Result<SealedBox, SealError> {
    let pk = <Kem as hpke::Kem>::PublicKey::from_bytes(recipient_pk).map_err(|_| SealError)?;
    let (encapped, ct) = hpke::single_shot_seal::<Aead, Kdf, Kem, _>(
        &OpModeS::Base,
        &pk,
        &ctx.info(),
        plaintext,
        &[],
        rng,
    )
    .map_err(|_| SealError)?;

    Ok(SealedBox {
        enc: to_32(&encapped.to_bytes()),
        ct,
    })
}

// Open a sealed box.
pub fn open(
    recipient: &KeyPair,
    ctx: SealContext,
    sealed: &SealedBox,
) -> Result<Vec<u8>, SealError> {
    let encapped =
        <Kem as hpke::Kem>::EncappedKey::from_bytes(&sealed.enc).map_err(|_| SealError)?;
    hpke::single_shot_open::<Aead, Kdf, Kem>(
        &OpModeR::Base,
        &recipient.secret,
        &encapped,
        &ctx.info(),
        &sealed.ct,
        &[],
    )
    .map_err(|_| SealError)
}

// Seal a 16-byte field element
pub fn seal_scalar<R: RngCore + CryptoRng>(
    recipient_pk: &[u8; 32],
    ctx: SealContext,
    scalar: &[u8; 16],
    rng: &mut R,
) -> Result<SealedBox, SealError> {
    let b = seal(recipient_pk, ctx, scalar, rng)?;
    debug_assert!(b.seals_a_scalar());

    Ok(b)
}

pub fn open_scalar(
    recipient: &KeyPair,
    ctx: SealContext,
    sealed: &SealedBox,
) -> Result<[u8; 16], SealError> {
    let pt = open(recipient, ctx, sealed)?;
    if pt.len() != 16 {
        return Err(SealError);
    }
    let mut out = [0u8; 16];
    out.copy_from_slice(&pt);

    Ok(out)
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("unseal failed")]
pub struct SealError;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{PairScope, UserId};
    use rand::SeedableRng;

    fn rng() -> rand_chacha::ChaCha20Rng {
        rand_chacha::ChaCha20Rng::seed_from_u64(1)
    }

    fn pid(n: u8) -> PairId {
        PairId::derive(
            &[n; 32],
            &UserId([1u8; 32]),
            &UserId([2u8; 32]),
            PairScope::Persistent,
        )
    }

    fn match_ctx(member: u8, role: Role) -> SealContext {
        SealContext::MatchShare {
            epoch: Epoch(1),
            pair_id: pid(7),
            member: MemberIdx(member),
            role,
        }
    }

    fn like_ctx(role: Role, member: u8) -> SealContext {
        SealContext::LikeShare {
            epoch: Epoch(1),
            pair_id: pid(7),
            role,
            member: MemberIdx(member),
        }
    }

    #[test]
    fn round_trip() {
        let mut r = rng();
        let kp = KeyPair::generate(&mut r);
        let s = [42u8; 16];
        let b = seal_scalar(&kp.public_bytes(), match_ctx(0, Role::X), &s, &mut r).unwrap();

        assert_eq!(open_scalar(&kp, match_ctx(0, Role::X), &b).unwrap(), s);
    }

    #[test]
    fn sealed_scalar_has_the_size_payload_expects() {
        let mut r = rng();
        let kp = KeyPair::generate(&mut r);
        let b = seal_scalar(
            &kp.public_bytes(),
            match_ctx(0, Role::X),
            &[1u8; 16],
            &mut r,
        )
        .unwrap();

        assert_eq!(b.ct.len(), SealedBox::SEALED_SCALAR_CT_LEN);
        assert_eq!(b.enc.len(), ENC_LEN);
        assert!(b.seals_a_scalar());
    }

    #[test]
    fn wrong_recipient_cannot_open() {
        let mut r = rng();
        let kp = KeyPair::generate(&mut r);
        let other = KeyPair::generate(&mut r);
        let b = seal_scalar(
            &kp.public_bytes(),
            match_ctx(0, Role::X),
            &[1u8; 16],
            &mut r,
        )
        .unwrap();

        assert_eq!(
            open_scalar(&other, match_ctx(0, Role::X), &b),
            Err(SealError)
        );
    }

    #[test]
    fn match_share_cannot_be_moved_between_committee_members() {
        let mut r = rng();
        let bob = KeyPair::generate(&mut r);
        let c1_box = seal_scalar(
            &bob.public_bytes(),
            match_ctx(0, Role::X),
            &[77u8; 16],
            &mut r,
        )
        .unwrap();

        assert_eq!(
            open_scalar(&bob, match_ctx(0, Role::X), &c1_box).unwrap(),
            [77u8; 16]
        );
        assert_eq!(
            open_scalar(&bob, match_ctx(1, Role::X), &c1_box),
            Err(SealError),
            "C1's share must not open as C2's, or the user double-counts one member"
        );
    }

    #[test]
    fn match_share_cannot_be_moved_between_the_two_users() {
        let mut r = rng();
        let user = KeyPair::generate(&mut r);
        let b = seal_scalar(
            &user.public_bytes(),
            match_ctx(0, Role::X),
            &[5u8; 16],
            &mut r,
        )
        .unwrap();

        assert_eq!(
            open_scalar(&user, match_ctx(0, Role::Y), &b),
            Err(SealError)
        );
    }

    #[test]
    fn like_share_cannot_be_replayed_from_one_user_as_the_other() {
        let mut r = rng();
        let member = KeyPair::generate(&mut r);
        let alice_share = seal_scalar(
            &member.public_bytes(),
            like_ctx(Role::X, 1),
            &[9u8; 16],
            &mut r,
        )
        .unwrap();

        assert_eq!(
            open_scalar(&member, like_ctx(Role::X, 1), &alice_share).unwrap(),
            [9u8; 16]
        );
        assert_eq!(
            open_scalar(&member, like_ctx(Role::Y, 1), &alice_share),
            Err(SealError),
            "Alice's share must not open as Bob's"
        );
    }

    #[test]
    fn direction_is_bound() {
        let mut r = rng();
        let kp = KeyPair::generate(&mut r);
        let b = seal_scalar(&kp.public_bytes(), like_ctx(Role::X, 0), &[1u8; 16], &mut r).unwrap();

        assert_eq!(open_scalar(&kp, match_ctx(0, Role::X), &b), Err(SealError));
    }

    #[test]
    fn pair_and_epoch_are_bound() {
        let mut r = rng();
        let kp = KeyPair::generate(&mut r);
        let base = match_ctx(0, Role::X);
        let b = seal_scalar(&kp.public_bytes(), base, &[1u8; 16], &mut r).unwrap();

        let other_pair = SealContext::MatchShare {
            epoch: Epoch(1),
            pair_id: pid(8),
            member: MemberIdx(0),
            role: Role::X,
        };

        let other_epoch = SealContext::MatchShare {
            epoch: Epoch(2),
            pair_id: pid(7),
            member: MemberIdx(0),
            role: Role::X,
        };

        assert_eq!(open_scalar(&kp, other_pair, &b), Err(SealError));
        assert_eq!(open_scalar(&kp, other_epoch, &b), Err(SealError));
    }

    #[test]
    fn tampered_ciphertext_fails() {
        let mut r = rng();
        let kp = KeyPair::generate(&mut r);
        let mut b = seal_scalar(
            &kp.public_bytes(),
            match_ctx(0, Role::X),
            &[1u8; 16],
            &mut r,
        )
        .unwrap();
        b.ct[0] ^= 1;

        assert_eq!(open_scalar(&kp, match_ctx(0, Role::X), &b), Err(SealError));
    }

    #[test]
    fn tampered_encapsulated_key_fails() {
        let mut r = rng();
        let kp = KeyPair::generate(&mut r);
        let mut b = seal_scalar(
            &kp.public_bytes(),
            match_ctx(0, Role::X),
            &[1u8; 16],
            &mut r,
        )
        .unwrap();
        b.enc[0] ^= 1;

        assert_eq!(open_scalar(&kp, match_ctx(0, Role::X), &b), Err(SealError));
    }

    #[test]
    fn sealing_is_randomised() {
        let mut r = rng();
        let kp = KeyPair::generate(&mut r);
        let a = seal_scalar(
            &kp.public_bytes(),
            match_ctx(0, Role::X),
            &[1u8; 16],
            &mut r,
        )
        .unwrap();
        let b = seal_scalar(
            &kp.public_bytes(),
            match_ctx(0, Role::X),
            &[1u8; 16],
            &mut r,
        )
        .unwrap();

        assert_ne!(a.enc, b.enc);
        assert_ne!(a.ct, b.ct);
    }

    #[test]
    fn like_and_ignore_are_indistinguishable_on_the_wire() {
        let mut r = rng();
        let kp = KeyPair::generate(&mut r);
        let like =
            seal_scalar(&kp.public_bytes(), like_ctx(Role::X, 0), &[1u8; 16], &mut r).unwrap();
        let ignore =
            seal_scalar(&kp.public_bytes(), like_ctx(Role::X, 0), &[0u8; 16], &mut r).unwrap();

        assert_eq!(like.ct.len(), ignore.ct.len());
    }

    #[test]
    fn keypair_survives_a_restart() {
        let mut r = rng();
        let kp = KeyPair::generate(&mut r);
        let b = seal_scalar(
            &kp.public_bytes(),
            match_ctx(0, Role::X),
            &[3u8; 16],
            &mut r,
        )
        .unwrap();

        let restored = KeyPair::from_secret_bytes(&kp.secret_bytes()).unwrap();

        assert_eq!(restored.public_bytes(), kp.public_bytes());
        assert_eq!(
            open_scalar(&restored, match_ctx(0, Role::X), &b).unwrap(),
            [3u8; 16]
        );
    }

    #[test]
    fn debug_never_prints_the_secret() {
        let mut r = rng();
        let kp = KeyPair::generate(&mut r);
        let shown = format!("{:?}", kp);
        assert!(!shown.contains(&hex::encode(kp.secret_bytes())));
    }

    #[test]
    fn sealed_box_round_trips_through_postcard() {
        let mut r = rng();
        let kp = KeyPair::generate(&mut r);
        let b = seal_scalar(
            &kp.public_bytes(),
            match_ctx(0, Role::X),
            &[8u8; 16],
            &mut r,
        )
        .unwrap();
        let bytes = postcard::to_allocvec(&b).unwrap();
        let back: SealedBox = postcard::from_bytes(&bytes).unwrap();

        assert_eq!(b, back);
        assert_eq!(
            open_scalar(&kp, match_ctx(0, Role::X), &back).unwrap(),
            [8u8; 16]
        );
    }

    #[test]
    fn contexts_are_distinct_pairwise() {
        let mut seen = std::collections::HashSet::new();
        for member in 0..3u8 {
            for role in [Role::X, Role::Y] {
                assert!(seen.insert(like_ctx(role, member).info()));
                assert!(seen.insert(match_ctx(member, role).info()));
            }
        }

        assert_eq!(seen.len(), 12);
    }
}
