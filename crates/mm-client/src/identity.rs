use ed25519_dalek::SigningKey;
use mm_wire::ids::{Epoch, MemberIdx, PairId, PairScope, Role, UserId};
use mm_wire::payload::{CommitteeKeys, MalformedPost, PaillierPk, Payload, Profile, Register};
use mm_wire::seal::KeyPair;
use mm_wire::sortition::{SortitionPk, SortitionSecret};
use num_bigint::BigUint;
use rand::{CryptoRng, RngCore};
use serde::{Deserialize, Serialize};
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use x25519_dalek::{PublicKey as XPublicKey, StaticSecret};

const CTX_SIGNING: &str = "matchmaking.v1 device-signing-key";
const CTX_DH: &str = "matchmaking.v1 device-dh-key";
const CTX_COMMITTEE_SIGNING: &str = "matchmaking.v1 committee-signing-key";
const CTX_COMMITTEE_HPKE: &str = "matchmaking.v1 committee-hpke-key";
const CTX_TICKET: &str = "matchmaking.v1 placeholder-sortition-ticket";
const CTX_COMMITTEE_PAILLIER: &str = "matchmaking.v1 committee-paillier-seed";
const CTX_PAIR_TRIPLE: &str = "matchmaking.v1 committee-pair-triple-seed";

const KEYSTORE_VERSION: u16 = 1;

// A device's long term identity
pub struct Identity {
    master: [u8; 32],
    signing: SigningKey,
    dh_secret: StaticSecret,
    dh_public: [u8; 32],
    user_id: UserId,
}

impl Identity {
    pub fn generate<R: RngCore + CryptoRng>(rng: &mut R) -> Identity {
        let mut master = [0u8; 32];
        rng.fill_bytes(&mut master);
        Identity::from_master(&master)
    }

    // The 24 words that are this identity. BIP39 over the master secret
    pub fn recovery_phrase(&self) -> String {
        bip39::Mnemonic::from_entropy(&self.master)
            .expect("32 bytes is a valid BIP39 entropy length")
            .to_string()
    }

    pub fn from_phrase(phrase: &str) -> Result<Identity, IdentityError> {
        let master = master_from_phrase(phrase)?;
        Ok(Identity::from_master(&master))
    }

    pub fn from_master(master: &[u8; 32]) -> Identity {
        let signing = SigningKey::from_bytes(&blake3::derive_key(CTX_SIGNING, master));
        let dh_secret = StaticSecret::from(blake3::derive_key(CTX_DH, master));
        let dh_public = XPublicKey::from(&dh_secret).to_bytes();
        let user_id = UserId::from_verifying_key(&signing.verifying_key().to_bytes());
        Identity {
            master: *master,
            signing,
            dh_secret,
            dh_public,
            user_id,
        }
    }

    pub fn user_id(&self) -> UserId {
        self.user_id
    }

    pub fn signing_key(&self) -> &SigningKey {
        &self.signing
    }

    pub fn verifying_key_bytes(&self) -> [u8; 32] {
        self.signing.verifying_key().to_bytes()
    }

    pub fn dh_public(&self) -> [u8; 32] {
        self.dh_public
    }

    // The secret this device draws sortition tickets with
    pub fn sortition_secret(&self) -> SortitionSecret {
        SortitionSecret::from_master(&self.master)
    }

    pub fn sortition_pk(&self) -> SortitionPk {
        self.sortition_secret().public()
    }

    // The payload this device posts once, to become findable
    pub fn registration(&self) -> Payload {
        Payload::Register(Register {
            signing_pk: self.verifying_key_bytes(),
            dh_pk: self.dh_public,
            sortition_pk: self.sortition_pk(),
        })
    }

    // The public profile post
    pub fn profile_post(&self, profile: Profile) -> Result<Payload, IdentityError> {
        profile.well_formed()?;
        Ok(Payload::Profile(profile))
    }

    pub fn pair_with(&self, peer: &Peer, scope: PairScope) -> PairContext {
        let shared = self
            .dh_secret
            .diffie_hellman(&XPublicKey::from(peer.dh_pk))
            .to_bytes();
        let pair_id = PairId::derive(&shared, &self.user_id, &peer.user_id, scope);
        let role = Role::for_pair(&self.user_id, &peer.user_id);
        let secret = self.signing.to_bytes();

        PairContext {
            pair_id,
            role,
            pseudonym: SigningKey::from_bytes(&pair_id.pseudonym_seed(&secret, role)),
            reply: KeyPair::from_secret_bytes(&pair_id.reply_seed(&secret, role))
                .expect("32 bytes is always a valid X25519 secret"),
        }
    }
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Identity({})", self.user_id)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Peer {
    pub user_id: UserId,
    pub signing_pk: [u8; 32],
    pub dh_pk: [u8; 32],
    // Needed to check this user's sortition tickets
    pub sortition_pk: SortitionPk,
}

impl Peer {
    // Build a peer record from a registration post
    pub fn from_registration(author: &[u8; 32], reg: &Register) -> Result<Peer, IdentityError> {
        if author != &reg.signing_pk {
            return Err(IdentityError::RegistrationNotSelfSigned);
        }

        Ok(Peer {
            user_id: UserId::from_verifying_key(&reg.signing_pk),
            signing_pk: reg.signing_pk,
            dh_pk: reg.dh_pk,
            sortition_pk: reg.sortition_pk,
        })
    }
}

// Per pair keys
pub struct PairContext {
    pub pair_id: PairId,
    // Which input of the multiplication this device supplies
    pub role: Role,
    // Signs this device's posts for this pair
    pub pseudonym: SigningKey,
    // The committee seals this device's match share to this key
    pub reply: KeyPair,
}

impl PairContext {
    pub fn reply_pk(&self) -> [u8; 32] {
        self.reply.public_bytes()
    }

    pub fn pseudonym_pk(&self) -> [u8; 32] {
        self.pseudonym.verifying_key().to_bytes()
    }
}

impl std::fmt::Debug for PairContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PairContext({} as {:?})", self.pair_id, self.role)
    }
}

// A committee member's keys for one epoch
pub struct CommitteeIdentity {
    pub epoch: Epoch,
    pub member: MemberIdx,
    signing: SigningKey,
    hpke: KeyPair,
    paillier: mm_core::paillier::SecretKey,
    ticket: [u8; 32],
    // Master-derived, epoch-bound and never leaves the device
    pair_secret: [u8; 32],
}

impl CommitteeIdentity {
    // Generate an epoch's key
    pub fn generate<R: RngCore + CryptoRng>(
        identity: &Identity,
        epoch: Epoch,
        member: MemberIdx,
        paillier_bits: usize,
        rng: &mut R,
    ) -> CommitteeIdentity {
        let paillier = mm_core::paillier::SecretKey::generate(paillier_bits, rng);
        CommitteeIdentity::assemble(identity, epoch, member, paillier)
    }

    // Derive an epoch's keys deterministically from the device's own secret
    pub fn derive(
        identity: &Identity,
        epoch: Epoch,
        member: MemberIdx,
        paillier_bits: usize,
    ) -> CommitteeIdentity {
        let paillier = paillier_from_seed(
            &committee_paillier_seed(identity, epoch, member),
            paillier_bits,
        );
        CommitteeIdentity::assemble(identity, epoch, member, paillier)
    }

    // Assemble from a Paillier key computed elsewhere
    pub fn with_paillier(
        identity: &Identity,
        epoch: Epoch,
        member: MemberIdx,
        paillier: mm_core::paillier::SecretKey,
    ) -> CommitteeIdentity {
        CommitteeIdentity::assemble(identity, epoch, member, paillier)
    }

    fn assemble(
        identity: &Identity,
        epoch: Epoch,
        member: MemberIdx,
        paillier: mm_core::paillier::SecretKey,
    ) -> CommitteeIdentity {
        let mut h = blake3::Hasher::new_derive_key(CTX_COMMITTEE_SIGNING);
        h.update(&identity.master);
        h.update(&epoch.0.to_le_bytes());
        let signing = SigningKey::from_bytes(h.finalize().as_bytes());

        let mut h = blake3::Hasher::new_derive_key(CTX_COMMITTEE_HPKE);
        h.update(&identity.master);
        h.update(&epoch.0.to_le_bytes());
        let hpke = KeyPair::from_secret_bytes(h.finalize().as_bytes())
            .expect("32 bytes is always a valid X25519 secret");

        let mut h = blake3::Hasher::new_derive_key(CTX_TICKET);
        h.update(&identity.verifying_key_bytes());
        h.update(&epoch.0.to_le_bytes());
        let ticket = *h.finalize().as_bytes();

        let mut h = blake3::Hasher::new_derive_key(CTX_PAIR_TRIPLE);
        h.update(&identity.master);
        h.update(&epoch.0.to_le_bytes());
        h.update(&[member.0]);
        let pair_secret = *h.finalize().as_bytes();

        CommitteeIdentity {
            epoch,
            member,
            signing,
            hpke,
            paillier,
            ticket,
            pair_secret,
        }
    }

    pub fn signing_key(&self) -> &SigningKey {
        &self.signing
    }

    // Seed for one pair's triple shares and cross term noise
    pub fn pair_seed(&self, pair: &PairId) -> [u8; 32] {
        let mut h = blake3::Hasher::new_derive_key(CTX_PAIR_TRIPLE);
        h.update(&self.pair_secret);
        h.update(&pair.0);
        *h.finalize().as_bytes()
    }

    pub fn hpke(&self) -> &KeyPair {
        &self.hpke
    }

    pub fn paillier(&self) -> &mm_core::paillier::SecretKey {
        &self.paillier
    }

    // Sortition ticket
    pub fn ticket(&self) -> [u8; 32] {
        self.ticket
    }

    // The keys this member publishes for the epoch.
    pub fn announcement(&self) -> Payload {
        let n_bytes = self.paillier.public().n.to_bytes_be();
        Payload::CommitteeKeys(CommitteeKeys {
            epoch: self.epoch,
            member: self.member,
            paillier_pk: PaillierPk(n_bytes),
            hpke_pk: self.hpke.public_bytes(),
            ticket: self.ticket,
        })
    }
}

impl std::fmt::Debug for CommitteeIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "CommitteeIdentity(epoch {:?}, {:?})",
            self.epoch, self.member
        )
    }
}

const TRUNCATION_SUSPICION: usize = 512;

fn looks_truncated(words: &[&str]) -> bool {
    let list = bip39::Language::English.word_list();
    let mut highest = 0usize;
    for w in words {
        match list.iter().position(|x| x == w) {
            Some(i) => highest = highest.max(i),
            // An unknown word is a different failure and is reported as one
            None => return false,
        }
    }
    highest < TRUNCATION_SUSPICION
}

// Recover the master secret from a phrase, with the failure located
pub fn master_from_phrase(phrase: &str) -> Result<[u8; 32], IdentityError> {
    let words: Vec<&str> = phrase.split_whitespace().collect();
    let normalised = words.join(" ").to_lowercase();
    let lowered: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let refs: Vec<&str> = lowered.iter().map(|s| s.as_str()).collect();

    let m = bip39::Mnemonic::parse_normalized(&normalised).map_err(|e| match e {
        bip39::Error::UnknownWord(i) => IdentityError::UnknownWord(i),
        bip39::Error::BadWordCount(n) => IdentityError::WrongWordCount(n),
        // Every word is real but the phrase as a whole is not one we issued
        _ if looks_truncated(&refs) => IdentityError::TruncatedWordList,
        _ => IdentityError::BadChecksum,
    })?;
    let (bytes, len) = m.to_entropy_array();
    if len != 32 {
        return Err(IdentityError::WrongWordCount(
            phrase.split_whitespace().count(),
        ));
    }
    Ok(bytes[..32].try_into().expect("checked"))
}

// Seed for this device's Paillier key in one epoch and seat
pub fn committee_paillier_seed(identity: &Identity, epoch: Epoch, member: MemberIdx) -> [u8; 32] {
    let mut h = blake3::Hasher::new_derive_key(CTX_COMMITTEE_PAILLIER);
    h.update(&identity.master);
    h.update(&epoch.0.to_le_bytes());
    // Included so a device that somehow served two seats in one epoch does not use one keypair for both
    h.update(&[member.0]);
    *h.finalize().as_bytes()
}

pub fn paillier_from_seed(seed: &[u8; 32], paillier_bits: usize) -> mm_core::paillier::SecretKey {
    use rand::SeedableRng;
    let mut rng = rand_chacha::ChaCha20Rng::from_seed(*seed);
    mm_core::paillier::SecretKey::generate(paillier_bits, &mut rng)
}

/// Size of the word list backing phrases. Always 2048
pub fn wordlist_size() -> usize {
    bip39::Language::English.word_list().len()
}

pub fn word_candidates(prefix: &str) -> Vec<&'static str> {
    let p = prefix.trim().to_lowercase();
    if p.is_empty() {
        return Vec::new();
    }
    bip39::Language::English
        .word_list()
        .iter()
        .copied()
        .filter(|w| w.starts_with(&p))
        .take(8)
        .collect()
}

// Lowest ticket owns the public d*e term
pub fn de_owner(tickets: &[(MemberIdx, [u8; 32])]) -> Option<MemberIdx> {
    tickets
        .iter()
        .min_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)))
        .map(|(m, _)| *m)
}

#[derive(Serialize, Deserialize)]
struct KeystoreFile {
    version: u16,
    master_hex: String,
    // Present only for committee members
    committee: Option<CommitteeFile>,
}

#[derive(Serialize, Deserialize)]
struct CommitteeFile {
    epoch: u64,
    member: u8,
    paillier_p_hex: String,
    paillier_q_hex: String,
}

// What a device loads at startup
pub struct Keystore {
    pub identity: Identity,
    pub committee: Option<CommitteeIdentity>,
}

impl Keystore {
    // Serialise to JSON
    pub fn to_json(&self) -> Result<String, IdentityError> {
        Ok(serde_json::to_string_pretty(&self.to_file())?)
    }

    pub fn from_json(text: &str) -> Result<Keystore, IdentityError> {
        Keystore::from_file(serde_json::from_str(text)?)
    }

    fn to_file(&self) -> KeystoreFile {
        let committee = self.committee.as_ref().map(|c| {
            let (p, q) = c.paillier.primes();
            CommitteeFile {
                epoch: c.epoch.0,
                member: c.member.0,
                paillier_p_hex: hex::encode(p.to_bytes_be()),
                paillier_q_hex: hex::encode(q.to_bytes_be()),
            }
        });
        KeystoreFile {
            version: KEYSTORE_VERSION,
            master_hex: hex::encode(self.identity.master),
            committee,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn save(&self, path: &Path) -> Result<(), IdentityError> {
        write_private(path, self.to_json()?.as_bytes())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn load(path: &Path) -> Result<Keystore, IdentityError> {
        check_permissions(path)?;
        Keystore::from_json(&std::fs::read_to_string(path)?)
    }

    fn from_file(file: KeystoreFile) -> Result<Keystore, IdentityError> {
        if file.version != KEYSTORE_VERSION {
            return Err(IdentityError::KeystoreVersion {
                expected: KEYSTORE_VERSION,
                found: file.version,
            });
        }
        let raw = hex::decode(&file.master_hex).map_err(|_| IdentityError::KeystoreCorrupt)?;
        let master: [u8; 32] = raw.try_into().map_err(|_| IdentityError::KeystoreCorrupt)?;
        let identity = Identity::from_master(&master);

        let committee = match file.committee {
            None => None,
            Some(c) => {
                let p = BigUint::from_bytes_be(
                    &hex::decode(&c.paillier_p_hex).map_err(|_| IdentityError::KeystoreCorrupt)?,
                );
                let q = BigUint::from_bytes_be(
                    &hex::decode(&c.paillier_q_hex).map_err(|_| IdentityError::KeystoreCorrupt)?,
                );
                Some(CommitteeIdentity::assemble(
                    &identity,
                    Epoch(c.epoch),
                    MemberIdx(c.member),
                    mm_core::paillier::SecretKey::from_primes(p, q),
                ))
            }
        };
        Ok(Keystore {
            identity,
            committee,
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), IdentityError> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(path)?;
    f.write_all(bytes)?;
    f.flush()?;

    Ok(())
}

#[cfg(all(unix, not(target_arch = "wasm32")))]
fn check_permissions(path: &Path) -> Result<(), IdentityError> {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(path)?.permissions().mode() & 0o077;
    if mode != 0 {
        return Err(IdentityError::KeystoreTooPermissive(mode));
    }
    Ok(())
}

#[cfg(all(not(unix), not(target_arch = "wasm32")))]
fn check_permissions(_path: &Path) -> Result<(), IdentityError> {
    Ok(())
}

#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    #[error("registration is not self-signed: the author key does not match the key inside it")]
    RegistrationNotSelfSigned,
    #[error("profile rejected: {0}")]
    BadProfile(#[from] MalformedPost),
    #[error("keystore version mismatch: expected {expected}, found {found}")]
    KeystoreVersion { expected: u16, found: u16 },
    #[error("keystore is readable by other users (mode bits {0:o}); refusing to load")]
    KeystoreTooPermissive(u32),
    #[error("keystore is corrupt")]
    KeystoreCorrupt,
    #[error("word {0} is not in the recovery word list")]
    UnknownWord(usize),
    #[error("a recovery phrase is 24 words; got {0}")]
    WrongWordCount(usize),
    #[error("those words are all valid but the phrase is not -- check for a swapped pair")]
    BadChecksum,
    #[error(
        "every word here comes from the opening of the word list, which means the phrase was \
         generated from a truncated copy of it rather than the real 2048-word list -- this is a \
         wordlist bug in whatever produced the phrase, not a problem with the phrase's owner"
    )]
    TruncatedWordList,
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
}

#[cfg(test)]
mod tests {
    use super::*;
    use mm_wire::seal::{open_scalar, seal_scalar, SealContext};
    use rand::SeedableRng;

    fn rng() -> rand_chacha::ChaCha20Rng {
        rand_chacha::ChaCha20Rng::seed_from_u64(11)
    }

    fn alice() -> Identity {
        Identity::from_master(&[0xA1; 32])
    }
    fn bob() -> Identity {
        Identity::from_master(&[0xB0; 32])
    }

    fn peer_of(id: &Identity) -> Peer {
        Peer {
            user_id: id.user_id(),
            signing_pk: id.verifying_key_bytes(),
            dh_pk: id.dh_public(),
            sortition_pk: id.sortition_pk(),
        }
    }

    #[test]
    fn the_master_secret_determines_everything() {
        let a = Identity::from_master(&[7u8; 32]);
        let b = Identity::from_master(&[7u8; 32]);
        assert_eq!(a.user_id(), b.user_id());
        assert_eq!(a.verifying_key_bytes(), b.verifying_key_bytes());
        assert_eq!(a.dh_public(), b.dh_public());
    }

    #[test]
    fn different_masters_give_different_identities() {
        assert_ne!(alice().user_id(), bob().user_id());
        assert_ne!(alice().dh_public(), bob().dh_public());
    }

    #[test]
    fn signing_and_dh_keys_are_independent() {
        let a = alice();
        assert_ne!(a.verifying_key_bytes(), a.dh_public());
        assert_ne!(a.signing_key().to_bytes(), a.dh_public());
    }

    #[test]
    fn user_id_matches_the_published_signing_key() {
        let a = alice();
        let Payload::Register(r) = a.registration() else {
            panic!()
        };
        assert_eq!(UserId::from_verifying_key(&r.signing_pk), a.user_id());
    }

    #[test]
    fn both_sides_derive_the_same_pair_id_and_opposite_roles() {
        let (a, b) = (alice(), bob());
        let ac = a.pair_with(&peer_of(&b), PairScope::Persistent);
        let bc = b.pair_with(&peer_of(&a), PairScope::Persistent);

        assert_eq!(ac.pair_id, bc.pair_id, "the rendezvous point must agree");
        assert_eq!(ac.role, bc.role.opposite());
    }

    #[test]
    fn the_two_parties_get_different_pseudonyms_and_reply_keys() {
        let (a, b) = (alice(), bob());
        let ac = a.pair_with(&peer_of(&b), PairScope::Persistent);
        let bc = b.pair_with(&peer_of(&a), PairScope::Persistent);
        assert_ne!(ac.pseudonym_pk(), bc.pseudonym_pk());
        assert_ne!(ac.reply_pk(), bc.reply_pk());
    }

    #[test]
    fn a_pseudonym_does_not_reveal_the_device() {
        let a = alice();
        let ctx = a.pair_with(&peer_of(&bob()), PairScope::Persistent);
        assert_ne!(ctx.pseudonym_pk(), a.verifying_key_bytes());
        assert_ne!(ctx.reply_pk(), a.dh_public());
    }

    #[test]
    fn pseudonyms_are_unlinkable_across_pairs() {
        let a = alice();
        let c = Identity::from_master(&[0xC0; 32]);
        let with_b = a.pair_with(&peer_of(&bob()), PairScope::Persistent);
        let with_c = a.pair_with(&peer_of(&c), PairScope::Persistent);
        assert_ne!(with_b.pseudonym_pk(), with_c.pseudonym_pk());
        assert_ne!(with_b.reply_pk(), with_c.reply_pk());
    }

    #[test]
    fn epoch_scope_rotates_the_pair_id() {
        let (a, b) = (alice(), bob());
        let p = peer_of(&b);
        let e1 = a.pair_with(&p, PairScope::Epoch(Epoch(1))).pair_id;
        let e2 = a.pair_with(&p, PairScope::Epoch(Epoch(2))).pair_id;
        assert_ne!(e1, e2);
    }

    // The property the whole derivation exists for
    #[test]
    fn a_restarted_client_can_still_open_its_match_shares() {
        let (a, b) = (alice(), bob());
        let ctx = a.pair_with(&peer_of(&b), PairScope::Persistent);

        // Committee seals a share to the reply key it saw on the board
        let sc = SealContext::MatchShare {
            epoch: Epoch(1),
            pair_id: ctx.pair_id,
            member: MemberIdx(0),
            role: ctx.role,
        };
        let boxed = seal_scalar(&ctx.reply_pk(), sc, &[42u8; 16], &mut rng()).unwrap();

        // Client dies, comes back holding only the master secret
        let revived = Identity::from_master(&[0xA1; 32]);
        let ctx2 = revived.pair_with(&peer_of(&b), PairScope::Persistent);
        assert_eq!(ctx2.reply_pk(), ctx.reply_pk());
        assert_eq!(open_scalar(&ctx2.reply, sc, &boxed).unwrap(), [42u8; 16]);
    }

    #[test]
    fn the_sortition_key_rides_on_the_master_like_everything_else() {
        let a = alice();
        assert_eq!(
            a.sortition_pk(),
            Identity::from_master(&[0xA1; 32]).sortition_pk()
        );
        assert_ne!(a.sortition_pk(), bob().sortition_pk());

        let revived = Identity::from_phrase(&a.recovery_phrase()).unwrap();
        assert_eq!(revived.sortition_pk(), a.sortition_pk());

        let Payload::Register(reg) = a.registration() else {
            panic!()
        };
        assert_eq!(reg.sortition_pk, a.sortition_pk());
    }

    #[test]
    fn a_valid_profile_is_accepted_and_an_invalid_one_is_caught_locally() {
        let a = alice();
        let good = Profile {
            display_name: "Ada".into(),
            bio: "".into(),
            age: 31,
            photos: Vec::new(),
            prompts: Vec::new(),
        };
        assert!(matches!(a.profile_post(good).unwrap(), Payload::Profile(_)));

        let bad = Profile {
            display_name: String::new(),
            bio: "".into(),
            age: 30,
            photos: Vec::new(),
            prompts: Vec::new(),
        };
        assert!(
            a.profile_post(bad).is_err(),
            "reject at the call site rather than after a round trip to the board"
        );
    }

    #[test]
    fn a_phrase_round_trips_to_the_same_person() {
        let a = alice();
        let phrase = a.recovery_phrase();
        assert_eq!(phrase.split_whitespace().count(), 24);

        let back = Identity::from_phrase(&phrase).unwrap();
        assert_eq!(back.user_id(), a.user_id());
        assert_eq!(back.dh_public(), a.dh_public());
    }

    #[test]
    fn phrases_survive_whitespace_and_case() {
        let a = alice();
        let p = a.recovery_phrase();
        let messy = format!("  {}  ", p.to_uppercase().replace(' ', "\n  "));
        assert_eq!(
            Identity::from_phrase(&messy).unwrap().user_id(),
            a.user_id()
        );
    }

    #[test]
    fn a_misspelled_word_is_located_rather_than_rejected_wholesale() {
        let a = alice();
        let mut words: Vec<String> = a
            .recovery_phrase()
            .split_whitespace()
            .map(String::from)
            .collect();
        words[7] = "zzzzz".into();
        match Identity::from_phrase(&words.join(" ")) {
            Err(IdentityError::UnknownWord(i)) => assert_eq!(i, 7, "point at the bad word"),
            other => panic!("expected UnknownWord, got {other:?}"),
        }
    }

    #[test]
    fn a_transposition_fails_the_checksum() {
        let a = alice();
        let mut words: Vec<String> = a
            .recovery_phrase()
            .split_whitespace()
            .map(String::from)
            .collect();
        words.swap(3, 4);
        if words[3] == words[4] {
            return;
        }
        assert!(matches!(
            Identity::from_phrase(&words.join(" ")),
            Err(IdentityError::BadChecksum)
        ));
    }

    #[test]
    fn a_phrase_from_a_truncated_wordlist_names_its_own_cause() {
        // 24 real BIP39 words, all from the opening stretch -- exactly what a
        // 400-word mock list produces.
        let from_mock = "airport beauty before bounce clap calm chicken clay birth banana \
                         cupboard crisp canal cloth cruise always burden cluster age biology \
                         artwork accident amateur ball";
        assert_eq!(from_mock.split_whitespace().count(), 24);
        assert!(
            matches!(
                Identity::from_phrase(from_mock),
                Err(IdentityError::TruncatedWordList)
            ),
            "should identify the wordlist, not blame the phrase"
        );
    }

    #[test]
    fn a_real_phrase_is_never_mistaken_for_a_truncated_one() {
        for seed in 0..64u8 {
            let id = Identity::from_master(&[seed; 32]);
            let p = id.recovery_phrase();
            assert_eq!(Identity::from_phrase(&p).unwrap().user_id(), id.user_id());
        }
    }

    #[test]
    fn a_short_phrase_says_so() {
        assert!(matches!(
            Identity::from_phrase("abandon abandon abandon"),
            Err(IdentityError::WrongWordCount(3))
        ));
    }

    #[test]
    fn different_identities_get_different_phrases() {
        assert_ne!(alice().recovery_phrase(), bob().recovery_phrase());
    }

    #[test]
    fn the_wordlist_is_whole() {
        assert_eq!(wordlist_size(), 2048);
        assert_eq!(word_candidates("zeb"), vec!["zebra"]);
    }

    #[test]
    fn autocomplete_narrows_quickly() {
        assert!(word_candidates("").is_empty());
        let four = word_candidates("aban");
        assert_eq!(
            four,
            vec!["abandon"],
            "four characters should identify one word"
        );
        assert!(word_candidates("ab").len() > 1);
        assert!(word_candidates("ZZZ").is_empty());
    }

    #[test]
    fn a_key_built_from_a_seed_elsewhere_matches_deriving_it_here() {
        let a = alice();
        let inline = CommitteeIdentity::derive(&a, Epoch(2), MemberIdx(1), 1024);

        let seed = committee_paillier_seed(&a, Epoch(2), MemberIdx(1));
        let elsewhere = paillier_from_seed(&seed, 1024);
        let assembled = CommitteeIdentity::with_paillier(&a, Epoch(2), MemberIdx(1), elsewhere);

        assert_eq!(
            inline.paillier().public().n,
            assembled.paillier().public().n
        );
        match (inline.announcement(), assembled.announcement()) {
            (Payload::CommitteeKeys(x), Payload::CommitteeKeys(y)) => assert_eq!(x, y),
            _ => panic!(),
        }
    }

    #[test]
    fn a_seed_carries_no_identity() {
        // Two people on the same seat and epoch must not collide, and the seed must not be reconstructible from public position alone
        let s1 = committee_paillier_seed(&alice(), Epoch(1), MemberIdx(0));
        let s2 = committee_paillier_seed(&bob(), Epoch(1), MemberIdx(0));
        assert_ne!(s1, s2);
        assert_ne!(
            s1,
            committee_paillier_seed(&alice(), Epoch(2), MemberIdx(0))
        );
        assert_ne!(
            s1,
            committee_paillier_seed(&alice(), Epoch(1), MemberIdx(1))
        );
    }

    #[test]
    fn derived_committee_keys_are_reproducible() {
        let a = alice();
        let x = CommitteeIdentity::derive(&a, Epoch(4), MemberIdx(1), 1024);
        let y = CommitteeIdentity::derive(&a, Epoch(4), MemberIdx(1), 1024);
        assert_eq!(
            x.paillier().public().n,
            y.paillier().public().n,
            "restoring mid-epoch must return the key that was already published"
        );
    }

    #[test]
    fn derived_keys_are_separated_by_epoch_member_and_person() {
        let (a, b) = (alice(), bob());
        let base = CommitteeIdentity::derive(&a, Epoch(1), MemberIdx(0), 1024);
        for other in [
            CommitteeIdentity::derive(&a, Epoch(2), MemberIdx(0), 1024),
            CommitteeIdentity::derive(&a, Epoch(1), MemberIdx(1), 1024),
            CommitteeIdentity::derive(&b, Epoch(1), MemberIdx(0), 1024),
        ] {
            assert_ne!(base.paillier().public().n, other.paillier().public().n);
        }
    }

    #[test]
    fn a_phrase_alone_restores_committee_keys() {
        // The property that makes the phrase a whole backup rather than a partial one
        let a = alice();
        let original = CommitteeIdentity::derive(&a, Epoch(7), MemberIdx(2), 1024);
        let published = original.paillier().public().n.clone();

        let revived = Identity::from_phrase(&a.recovery_phrase()).unwrap();
        let restored = CommitteeIdentity::derive(&revived, Epoch(7), MemberIdx(2), 1024);
        assert_eq!(restored.paillier().public().n, published);
    }

    #[test]
    fn a_registration_must_be_self_signed() {
        let a = alice();
        let Payload::Register(reg) = a.registration() else {
            panic!()
        };
        Peer::from_registration(&a.verifying_key_bytes(), &reg).unwrap();

        let forged = Register {
            signing_pk: reg.signing_pk,
            dh_pk: [0xEE; 32],
            sortition_pk: SortitionPk([0u8; 32]),
        };
        assert!(
            matches!(
                Peer::from_registration(&bob().verifying_key_bytes(), &forged),
                Err(IdentityError::RegistrationNotSelfSigned)
            ),
            "a valid signature proves who wrote it, not who it is about"
        );
    }

    #[test]
    fn committee_keys_are_epoch_separated() {
        let a = alice();
        let mut r = rng();
        let e1 = CommitteeIdentity::generate(&a, Epoch(1), MemberIdx(0), 1024, &mut r);
        let e2 = CommitteeIdentity::generate(&a, Epoch(2), MemberIdx(0), 1024, &mut r);
        assert_ne!(e1.signing_key().to_bytes(), e2.signing_key().to_bytes());
        assert_ne!(e1.hpke().public_bytes(), e2.hpke().public_bytes());
        assert_ne!(e1.ticket(), e2.ticket());
    }

    #[test]
    fn committee_signing_key_is_not_the_device_key() {
        let a = alice();
        let c = CommitteeIdentity::generate(&a, Epoch(1), MemberIdx(0), 1024, &mut rng());
        assert_ne!(c.signing_key().to_bytes(), a.signing_key().to_bytes());
    }

    #[test]
    fn announcement_carries_the_modulus_at_the_right_width() {
        let c = CommitteeIdentity::generate(&alice(), Epoch(1), MemberIdx(2), 1024, &mut rng());
        let Payload::CommitteeKeys(k) = c.announcement() else {
            panic!()
        };
        assert_eq!(k.paillier_pk.0.len(), 128, "1024-bit N is 128 bytes");
        assert_eq!(k.member, MemberIdx(2));
        assert_eq!(k.hpke_pk, c.hpke().public_bytes());
        c.announcement().well_formed(128).unwrap();
    }

    #[test]
    fn de_owner_is_the_lowest_ticket() {
        let t = vec![
            (MemberIdx(0), [9u8; 32]),
            (MemberIdx(1), [2u8; 32]),
            (MemberIdx(2), [5u8; 32]),
        ];
        assert_eq!(de_owner(&t), Some(MemberIdx(1)));
        assert_eq!(de_owner(&[]), None);
    }

    #[test]
    fn de_owner_breaks_ties_deterministically() {
        let t = vec![(MemberIdx(2), [1u8; 32]), (MemberIdx(0), [1u8; 32])];
        assert_eq!(de_owner(&t), Some(MemberIdx(0)));
    }

    #[test]
    fn a_keystore_round_trips_through_json_without_a_filesystem() {
        let json = Keystore {
            identity: alice(),
            committee: None,
        }
        .to_json()
        .unwrap();
        let back = Keystore::from_json(&json).unwrap();
        assert_eq!(back.identity.user_id(), alice().user_id());
        assert!(back.committee.is_none());
    }

    #[test]
    fn a_committee_keystore_survives_a_json_round_trip() {
        let a = alice();
        let c = CommitteeIdentity::generate(&a, Epoch(3), MemberIdx(1), 1024, &mut rng());
        let published = c.paillier().public().n.clone();
        let json = Keystore {
            identity: a,
            committee: Some(c),
        }
        .to_json()
        .unwrap();

        let c2 = Keystore::from_json(&json).unwrap().committee.unwrap();
        assert_eq!(c2.paillier().public().n, published);
        assert_eq!(c2.epoch, Epoch(3));
    }

    #[test]
    fn a_corrupt_json_keystore_is_refused() {
        assert!(Keystore::from_json("{}").is_err());
        assert!(
            Keystore::from_json(r#"{"version":1,"master_hex":"ab","committee":null}"#).is_err()
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_user_keystore_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("keystore.json");
        Keystore {
            identity: alice(),
            committee: None,
        }
        .save(&path)
        .unwrap();

        let back = Keystore::load(&path).unwrap();
        assert_eq!(back.identity.user_id(), alice().user_id());
        assert!(back.committee.is_none());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_committee_keystore_preserves_the_published_paillier_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("keystore.json");
        let a = alice();
        let c = CommitteeIdentity::generate(&a, Epoch(3), MemberIdx(1), 1024, &mut rng());
        let published = c.paillier().public().n.clone();
        let announced = c.announcement();

        Keystore {
            identity: a,
            committee: Some(c),
        }
        .save(&path)
        .unwrap();
        let back = Keystore::load(&path).unwrap();
        let c2 = back.committee.unwrap();

        assert_eq!(
            c2.paillier().public().n,
            published,
            "restarting with a different key would strand every ciphertext already sent"
        );
        assert_eq!(c2.epoch, Epoch(3));
        assert_eq!(c2.member, MemberIdx(1));
        // The whole announcement is byte-identical, so a re post dedupes
        match (announced, c2.announcement()) {
            (Payload::CommitteeKeys(x), Payload::CommitteeKeys(y)) => assert_eq!(x, y),
            _ => panic!(),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn keystore_is_written_unreadable_to_others() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("keystore.json");
        Keystore {
            identity: alice(),
            committee: None,
        }
        .save(&path)
        .unwrap();

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(
                mode & 0o077,
                0,
                "master secret must not be group/world readable"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_world_readable_keystore_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("keystore.json");
        Keystore {
            identity: alice(),
            committee: None,
        }
        .save(&path)
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();

        assert!(matches!(
            Keystore::load(&path),
            Err(IdentityError::KeystoreTooPermissive(_))
        ));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn an_old_keystore_version_is_refused_not_reinterpreted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("keystore.json");
        Keystore {
            identity: alice(),
            committee: None,
        }
        .save(&path)
        .unwrap();

        let mut v: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        v["version"] = serde_json::json!(KEYSTORE_VERSION + 1);
        write_private(&path, serde_json::to_vec(&v).unwrap().as_slice()).unwrap();

        assert!(matches!(
            Keystore::load(&path),
            Err(IdentityError::KeystoreVersion { .. })
        ));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_truncated_master_secret_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("keystore.json");
        Keystore {
            identity: alice(),
            committee: None,
        }
        .save(&path)
        .unwrap();

        let mut v: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        v["master_hex"] = serde_json::json!("abcd");
        write_private(&path, serde_json::to_vec(&v).unwrap().as_slice()).unwrap();

        assert!(matches!(
            Keystore::load(&path),
            Err(IdentityError::KeystoreCorrupt)
        ));
    }

    #[test]
    fn debug_output_never_leaks_key_material() {
        let a = alice();
        let ctx = a.pair_with(&peer_of(&bob()), PairScope::Persistent);
        let shown = format!("{:?} {:?}", a, ctx);
        assert!(!shown.contains(&hex::encode(a.signing_key().to_bytes())));
        assert!(!shown.contains(&hex::encode(ctx.pseudonym.to_bytes())));
    }

    #[test]
    fn generate_produces_distinct_identities() {
        let mut r = rng();
        let a = Identity::generate(&mut r);
        let b = Identity::generate(&mut r);
        assert_ne!(a.user_id(), b.user_id());
    }
}
