// Every kind of post that can appear on the bulletin board

use crate::ids::{Epoch, MemberIdx, PairId, Role};
use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u16 = 1;

// Committee size
pub const COMMITTEE_SIZE: usize = 3;

// Caps on profile fields
pub const MAX_DISPLAY_NAME: usize = 64;
pub const MAX_BIO: usize = 512;
pub const MAX_PHOTO_BYTES: usize = 200 * 1024;
/// All photos together
pub const MAX_PHOTOS_BYTES: usize = 1024 * 1024;
pub const MAX_PHOTOS: usize = 6;
pub const MAX_PROMPTS: usize = 3;
pub const MAX_PROMPT_ANSWER: usize = 300;
// Matchmaking between adults only
pub const MIN_AGE: u8 = 18;
pub const MAX_AGE: u8 = 120;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scalar(pub [u8; 16]);

impl std::fmt::Debug for Scalar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Scalar({})", hex::encode(&self.0[..6]))
    }
}

// A Paillier ciphertext
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaillierCt(pub Vec<u8>);

impl std::fmt::Debug for PaillierCt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PaillierCt({} bytes)", self.0.len())
    }
}

// A Paillier public key on the wire
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaillierPk(pub Vec<u8>);

impl std::fmt::Debug for PaillierPk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PaillierPk({} bits)", self.0.len() * 8)
    }
}

// HPKE sealed payload
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealedBox {
    pub enc: [u8; 32],
    pub ct: Vec<u8>,
}

impl SealedBox {
    pub const SEALED_SCALAR_CT_LEN: usize = 16 + 16;

    pub fn seals_a_scalar(&self) -> bool {
        self.ct.len() == Self::SEALED_SCALAR_CT_LEN
    }
}

impl std::fmt::Debug for SealedBox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SealedBox({} bytes)", self.ct.len())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Register {
    pub signing_pk: [u8; 32],
    pub dh_pk: [u8; 32],
    pub sortition_pk: crate::sortition::SortitionPk,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Photo {
    pub webp: Vec<u8>,
}

fn is_webp(bytes: &[u8]) -> bool {
    bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP"
}

// A prompt from the catalogue, and this person's answer
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prompt {
    pub id: u16,
    pub answer: String,
}

// One entry in the catalogue
pub struct PromptDef {
    pub id: u16,
    pub category: &'static str,
    pub text: &'static str,
}

// The prompts a person may answe
pub const PROMPTS: &[PromptDef] = &[
    // About me
    PromptDef {
        id: 1,
        category: "About me",
        text: "A hobby I would not give up",
    },
    PromptDef {
        id: 2,
        category: "About me",
        text: "The thing I am oddly good at",
    },
    PromptDef {
        id: 3,
        category: "About me",
        text: "I spend too much money on",
    },
    PromptDef {
        id: 4,
        category: "About me",
        text: "My most useless talent",
    },
    // Story time
    PromptDef {
        id: 10,
        category: "Story time",
        text: "The best trip I have been on",
    },
    PromptDef {
        id: 11,
        category: "Story time",
        text: "A time I completely misjudged something",
    },
    PromptDef {
        id: 12,
        category: "Story time",
        text: "The last time I was genuinely surprised",
    },
    PromptDef {
        id: 13,
        category: "Story time",
        text: "Something from this year I still think about",
    },
    // My take
    PromptDef {
        id: 20,
        category: "My take",
        text: "An opinion I will defend at length",
    },
    PromptDef {
        id: 21,
        category: "My take",
        text: "Something everyone likes that I do not",
    },
    PromptDef {
        id: 22,
        category: "My take",
        text: "A rule worth breaking",
    },
    PromptDef {
        id: 23,
        category: "My take",
        text: "The most overrated thing in this city",
    },
    // Small things
    PromptDef {
        id: 30,
        category: "Small things",
        text: "My order, every time",
    },
    PromptDef {
        id: 31,
        category: "Small things",
        text: "What I do when I cannot sleep",
    },
    PromptDef {
        id: 32,
        category: "Small things",
        text: "A small thing that made me happy this week",
    },
    PromptDef {
        id: 33,
        category: "Small things",
        text: "The sound I like most",
    },
    // Together
    PromptDef {
        id: 40,
        category: "Together",
        text: "A perfect Sunday looks like",
    },
    PromptDef {
        id: 41,
        category: "Together",
        text: "Where I would take you first",
    },
    PromptDef {
        id: 42,
        category: "Together",
        text: "Something I would like to learn with someone",
    },
    PromptDef {
        id: 43,
        category: "Together",
        text: "The best conversation I have had recently",
    },
    // Straight up
    PromptDef {
        id: 50,
        category: "Straight up",
        text: "I am looking for",
    },
    PromptDef {
        id: 51,
        category: "Straight up",
        text: "Do not match with me if",
    },
    PromptDef {
        id: 52,
        category: "Straight up",
        text: "The way to my heart is",
    },
    PromptDef {
        id: 53,
        category: "Straight up",
        text: "A dealbreaker for me",
    },
];

pub fn prompt_by_id(id: u16) -> Option<&'static PromptDef> {
    PROMPTS.iter().find(|p| p.id == id)
}

// Public profile shown to other users
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub display_name: String,
    pub bio: String,
    // Empty when unset
    pub age: u8,
    pub photos: Vec<Photo>,
    pub prompts: Vec<Prompt>,
}

impl Profile {
    pub fn well_formed(&self) -> Result<(), MalformedPost> {
        check(
            !self.display_name.trim().is_empty(),
            "display name is empty",
        )?;
        check(
            self.display_name.len() <= MAX_DISPLAY_NAME,
            "display name too long",
        )?;
        check(self.bio.len() <= MAX_BIO, "bio too long")?;

        check(
            !self.display_name.chars().any(|c| c.is_control()),
            "display name contains control characters",
        )?;
        check(self.age >= MIN_AGE, "age below the minimum")?;
        check(self.age <= MAX_AGE, "age above the maximum")?;

        check(self.photos.len() <= MAX_PHOTOS, "too many photos")?;
        let mut total = 0usize;
        for photo in &self.photos {
            check(!photo.webp.is_empty(), "empty photo")?;
            check(photo.webp.len() <= MAX_PHOTO_BYTES, "photo too large")?;
            check(is_webp(&photo.webp), "photo is not a WebP image")?;
            total += photo.webp.len();
        }
        check(
            total <= MAX_PHOTOS_BYTES,
            "photos exceed the total size limit",
        )?;

        check(self.prompts.len() <= MAX_PROMPTS, "too many prompts")?;
        for (i, p) in self.prompts.iter().enumerate() {
            check(prompt_by_id(p.id).is_some(), "unknown prompt")?;
            check(!p.answer.trim().is_empty(), "empty prompt answer")?;
            check(
                p.answer.len() <= MAX_PROMPT_ANSWER,
                "prompt answer too long",
            )?;
            check(
                !self.prompts[..i].iter().any(|q| q.id == p.id),
                "the same prompt answered twice",
            )?;
        }
        Ok(())
    }
}

/// A committee member publishing the keys it will serve an epoch with

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitteeKeys {
    pub epoch: Epoch,
    pub member: MemberIdx,
    pub paillier_pk: PaillierPk,
    /// X25519 key that users seal their like shares to
    pub hpke_pk: [u8; 32],
    /// Sortition ticket
    pub ticket: [u8; 32],
}

/// One user's half of a pair interaction
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LikeSubmission {
    pub epoch: Epoch,
    pub pair_id: PairId,
    pub role: Role,
    pub shares: Vec<SealedBox>,
    // Where to send the answer back
    pub reply_pk: [u8; 32],
}

impl LikeSubmission {
    pub fn well_formed(&self) -> bool {
        self.shares.len() == COMMITTEE_SIZE && self.shares.iter().all(|s| s.seals_a_scalar())
    }
}

/// Round A - triple shares published encrypted, with the masked like bits riding along
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TripleRoundA {
    pub epoch: Epoch,
    pub pair_id: PairId,
    pub member: MemberIdx,
    pub enc_a: PaillierCt,
    pub enc_b: PaillierCt,
    pub d_share: Scalar,
    pub e_share: Scalar,
}

/// Round B - one combined cross-term ciphertext for the pair {from, to}, encrypted under to's Paillier key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TripleRoundB {
    pub epoch: Epoch,
    pub pair_id: PairId,
    pub from: MemberIdx,
    pub to: MemberIdx,
    pub cross: PaillierCt,
}

// One user's entry in an epoch's committee draw
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SortitionTicket {
    pub epoch: Epoch,
    pub ticket: crate::sortition::Ticket,
}

/// Round C - this member's share of x * y, sealed separately to each user's reply_pk

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchShare {
    pub epoch: Epoch,
    pub pair_id: PairId,
    pub member: MemberIdx,
    pub sealed_for_x: SealedBox,
    pub sealed_for_y: SealedBox,
}

impl MatchShare {
    pub fn for_role(&self, role: Role) -> &SealedBox {
        match role {
            Role::X => &self.sealed_for_x,
            Role::Y => &self.sealed_for_y,
        }
    }

    pub fn well_formed(&self) -> bool {
        self.sealed_for_x.seals_a_scalar() && self.sealed_for_y.seals_a_scalar()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum PostKind {
    Register,
    Profile,
    SortitionTicket,
    CommitteeKeys,
    LikeSubmission,
    TripleRoundA,
    TripleRoundB,
    MatchShare,
}

// Variants are appended, never reordered or inserted
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Payload {
    Register(Register),
    CommitteeKeys(CommitteeKeys),
    LikeSubmission(LikeSubmission),
    TripleRoundA(TripleRoundA),
    TripleRoundB(TripleRoundB),
    MatchShare(MatchShare),
    Profile(Profile),
    SortitionTicket(SortitionTicket),
}

impl Payload {
    pub fn kind(&self) -> PostKind {
        match self {
            Payload::Register(_) => PostKind::Register,
            Payload::Profile(_) => PostKind::Profile,
            Payload::SortitionTicket(_) => PostKind::SortitionTicket,
            Payload::CommitteeKeys(_) => PostKind::CommitteeKeys,
            Payload::LikeSubmission(_) => PostKind::LikeSubmission,
            Payload::TripleRoundA(_) => PostKind::TripleRoundA,
            Payload::TripleRoundB(_) => PostKind::TripleRoundB,
            Payload::MatchShare(_) => PostKind::MatchShare,
        }
    }

    pub fn pair_id(&self) -> Option<PairId> {
        match self {
            Payload::Register(_)
            | Payload::Profile(_)
            | Payload::SortitionTicket(_)
            | Payload::CommitteeKeys(_) => None,
            Payload::LikeSubmission(p) => Some(p.pair_id),
            Payload::TripleRoundA(p) => Some(p.pair_id),
            Payload::TripleRoundB(p) => Some(p.pair_id),
            Payload::MatchShare(p) => Some(p.pair_id),
        }
    }

    pub fn epoch(&self) -> Option<Epoch> {
        match self {
            Payload::Register(_) | Payload::Profile(_) => None,
            Payload::SortitionTicket(p) => Some(p.epoch),
            Payload::CommitteeKeys(p) => Some(p.epoch),
            Payload::LikeSubmission(p) => Some(p.epoch),
            Payload::TripleRoundA(p) => Some(p.epoch),
            Payload::TripleRoundB(p) => Some(p.epoch),
            Payload::MatchShare(p) => Some(p.epoch),
        }
    }

    pub fn member(&self) -> Option<MemberIdx> {
        match self {
            Payload::CommitteeKeys(p) => Some(p.member),
            Payload::TripleRoundA(p) => Some(p.member),
            Payload::TripleRoundB(p) => Some(p.from),
            Payload::MatchShare(p) => Some(p.member),
            _ => None,
        }
    }

    pub fn well_formed(&self, paillier_bytes: usize) -> Result<(), MalformedPost> {
        let ct_len = 2 * paillier_bytes;
        match self {
            Payload::Register(_) => Ok(()),
            Payload::Profile(p) => p.well_formed(),
            Payload::SortitionTicket(_) => Ok(()),
            Payload::CommitteeKeys(p) => {
                check(p.paillier_pk.0.len() == paillier_bytes, "paillier_pk width")?;
                check(p.member.as_usize() < COMMITTEE_SIZE, "member out of range")
            }
            Payload::LikeSubmission(p) => check(p.well_formed(), "like submission shape"),
            Payload::TripleRoundA(p) => {
                check(p.enc_a.0.len() == ct_len, "enc_a width")?;
                check(p.enc_b.0.len() == ct_len, "enc_b width")?;
                check(p.member.as_usize() < COMMITTEE_SIZE, "member out of range")
            }
            Payload::TripleRoundB(p) => {
                check(p.cross.0.len() == ct_len, "cross width")?;
                check(p.from != p.to, "cross term addressed to self")?;
                check(
                    p.from.as_usize() < COMMITTEE_SIZE && p.to.as_usize() < COMMITTEE_SIZE,
                    "member out of range",
                )
            }
            Payload::MatchShare(p) => {
                check(p.well_formed(), "match share shape")?;
                check(p.member.as_usize() < COMMITTEE_SIZE, "member out of range")
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("malformed post: {0}")]
pub struct MalformedPost(pub &'static str);

fn check(cond: bool, why: &'static str) -> Result<(), MalformedPost> {
    if cond {
        Ok(())
    } else {
        Err(MalformedPost(why))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::PairScope;

    const PB: usize = 384;

    fn pid() -> PairId {
        PairId::derive(
            &[7u8; 32],
            &crate::ids::UserId([1u8; 32]),
            &crate::ids::UserId([2u8; 32]),
            PairScope::Persistent,
        )
    }

    fn sealed_scalar() -> SealedBox {
        SealedBox {
            enc: [9u8; 32],
            ct: vec![0u8; SealedBox::SEALED_SCALAR_CT_LEN],
        }
    }

    fn like() -> Payload {
        Payload::LikeSubmission(LikeSubmission {
            epoch: Epoch(1),
            pair_id: pid(),
            role: Role::X,
            shares: (0..COMMITTEE_SIZE).map(|_| sealed_scalar()).collect(),
            reply_pk: [4u8; 32],
        })
    }

    fn round_a() -> Payload {
        Payload::TripleRoundA(TripleRoundA {
            epoch: Epoch(1),
            pair_id: pid(),
            member: MemberIdx(1),
            enc_a: PaillierCt(vec![0u8; 2 * PB]),
            enc_b: PaillierCt(vec![0u8; 2 * PB]),
            d_share: Scalar([1u8; 16]),
            e_share: Scalar([2u8; 16]),
        })
    }

    #[test]
    fn every_variant_round_trips() {
        let posts = vec![
            Payload::Register(Register {
                signing_pk: [1u8; 32],
                dh_pk: [2u8; 32],
                sortition_pk: crate::sortition::SortitionPk([0u8; 32]),
            }),
            Payload::CommitteeKeys(CommitteeKeys {
                epoch: Epoch(1),
                member: MemberIdx(0),
                paillier_pk: PaillierPk(vec![0u8; PB]),
                hpke_pk: [3u8; 32],
                ticket: [0u8; 32],
            }),
            like(),
            round_a(),
            Payload::TripleRoundB(TripleRoundB {
                epoch: Epoch(1),
                pair_id: pid(),
                from: MemberIdx(2),
                to: MemberIdx(0),
                cross: PaillierCt(vec![0u8; 2 * PB]),
            }),
            Payload::MatchShare(MatchShare {
                epoch: Epoch(1),
                pair_id: pid(),
                member: MemberIdx(0),
                sealed_for_x: sealed_scalar(),
                sealed_for_y: sealed_scalar(),
            }),
        ];
        for p in &posts {
            let bytes = postcard::to_allocvec(p).unwrap();
            let back: Payload = postcard::from_bytes(&bytes).unwrap();
            assert_eq!(*p, back, "round trip failed for {:?}", p.kind());
            p.well_formed(PB).unwrap();
        }
    }

    #[test]
    fn encoding_is_deterministic() {
        let p = round_a();
        let a = postcard::to_allocvec(&p).unwrap();
        let b = postcard::to_allocvec(&p).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn wrong_width_ciphertext_is_rejected() {
        let mut p = round_a();
        if let Payload::TripleRoundA(ref mut r) = p {
            r.enc_a = PaillierCt(vec![0u8; 2 * PB - 1]);
        }
        assert_eq!(p.well_formed(PB), Err(MalformedPost("enc_a width")));
    }

    #[test]
    fn cross_term_to_self_is_rejected() {
        let p = Payload::TripleRoundB(TripleRoundB {
            epoch: Epoch(1),
            pair_id: pid(),
            from: MemberIdx(1),
            to: MemberIdx(1),
            cross: PaillierCt(vec![0u8; 2 * PB]),
        });
        assert_eq!(
            p.well_formed(PB),
            Err(MalformedPost("cross term addressed to self"))
        );
    }

    #[test]
    fn like_submission_needs_a_share_per_member() {
        let mut p = like();
        if let Payload::LikeSubmission(ref mut l) = p {
            l.shares.pop();
        }
        assert_eq!(
            p.well_formed(PB),
            Err(MalformedPost("like submission shape"))
        );
    }

    #[test]
    fn out_of_range_member_is_rejected() {
        let mut p = round_a();
        if let Payload::TripleRoundA(ref mut r) = p {
            r.member = MemberIdx(COMMITTEE_SIZE as u8);
        }
        assert_eq!(p.well_formed(PB), Err(MalformedPost("member out of range")));
    }

    fn tiny_webp() -> Photo {
        let mut b = b"RIFF\x00\x00\x00\x00WEBP".to_vec();
        b.extend_from_slice(&[0u8; 8]);
        Photo { webp: b }
    }

    fn photo_of(bytes: usize) -> Photo {
        let mut p = tiny_webp();
        p.webp.resize(bytes.max(20), 0);
        p
    }

    fn profile(name: &str) -> Profile {
        Profile {
            display_name: name.into(),
            bio: "likes long walks".into(),
            age: 30,
            photos: vec![tiny_webp(), tiny_webp()],
            prompts: vec![Prompt {
                id: 2,
                answer: "Escalators cannot break, they can only become stairs.".into(),
            }],
        }
    }

    #[test]
    fn a_well_formed_profile_round_trips() {
        let p = Payload::Profile(profile("Ada"));
        let back: Payload = postcard::from_bytes(&postcard::to_allocvec(&p).unwrap()).unwrap();
        assert_eq!(p, back);
        p.well_formed(PB).unwrap();
        assert_eq!(p.kind(), PostKind::Profile);
    }

    #[test]
    fn a_profile_belongs_to_no_pair_and_no_epoch() {
        let p = Payload::Profile(profile("Ada"));
        assert_eq!(p.pair_id(), None);
        assert_eq!(p.epoch(), None);
        assert_eq!(p.member(), None);
    }

    #[test]
    fn oversized_profile_fields_are_rejected() {
        let mut p = profile("Ada");
        p.display_name = "x".repeat(MAX_DISPLAY_NAME + 1);
        assert_eq!(p.well_formed(), Err(MalformedPost("display name too long")));

        let mut p = profile("Ada");
        p.bio = "x".repeat(MAX_BIO + 1);
        assert_eq!(p.well_formed(), Err(MalformedPost("bio too long")));
    }

    #[test]
    fn limits_are_counted_in_bytes_not_characters() {
        let mut p = profile("Ada");
        p.display_name = "é".repeat(MAX_DISPLAY_NAME);
        assert!(p.well_formed().is_err());
        p.display_name = "é".repeat(MAX_DISPLAY_NAME / 2);
        p.well_formed().unwrap();
    }

    #[test]
    fn an_empty_display_name_is_rejected() {
        let mut p = profile("Ada");
        p.display_name = "   ".into();
        assert_eq!(p.well_formed(), Err(MalformedPost("display name is empty")));
    }

    #[test]
    fn control_characters_in_a_name_are_rejected() {
        let mut p = profile("Ada");
        p.display_name = "Ada\n[system] verified".into();
        assert_eq!(
            p.well_formed(),
            Err(MalformedPost("display name contains control characters"))
        );
    }

    #[test]
    fn a_gallery_is_bounded_by_count_and_by_bytes() {
        let mut p = profile("Ada");
        p.photos = (0..MAX_PHOTOS).map(|_| tiny_webp()).collect();
        p.well_formed().unwrap();
        p.photos.push(tiny_webp());
        assert_eq!(p.well_formed(), Err(MalformedPost("too many photos")));

        let mut p = profile("Ada");
        p.photos = vec![photo_of(MAX_PHOTO_BYTES + 1)];
        assert_eq!(p.well_formed(), Err(MalformedPost("photo too large")));

        let mut p = profile("Ada");
        p.photos = (0..MAX_PHOTOS).map(|_| photo_of(MAX_PHOTO_BYTES)).collect();
        assert!(p.photos.iter().all(|q| q.webp.len() <= MAX_PHOTO_BYTES));
        assert_eq!(
            p.well_formed(),
            Err(MalformedPost("photos exceed the total size limit"))
        );

        let mut p = profile("Ada");
        p.photos = vec![Photo { webp: Vec::new() }];
        assert_eq!(p.well_formed(), Err(MalformedPost("empty photo")));
    }

    #[test]
    fn a_photo_must_actually_be_a_webp() {
        let mut p = profile("Ada");
        p.photos = vec![Photo {
            webp: b"<svg onload=alert(1)></svg>".to_vec(),
        }];
        assert_eq!(
            p.well_formed(),
            Err(MalformedPost("photo is not a WebP image"))
        );

        p.photos = vec![Photo {
            webp: b"RIFF".to_vec(),
        }];
        assert_eq!(
            p.well_formed(),
            Err(MalformedPost("photo is not a WebP image"))
        );
    }

    #[test]
    fn prompts_are_bounded_and_must_be_answered() {
        let mut p = profile("Ada");
        p.prompts = PROMPTS[..MAX_PROMPTS]
            .iter()
            .map(|d| Prompt {
                id: d.id,
                answer: "A".into(),
            })
            .collect();
        p.well_formed().unwrap();
        p.prompts.push(Prompt {
            id: PROMPTS[MAX_PROMPTS].id,
            answer: "A".into(),
        });
        assert_eq!(p.well_formed(), Err(MalformedPost("too many prompts")));

        let mut p = profile("Ada");
        p.prompts = vec![Prompt {
            id: 1,
            answer: "   ".into(),
        }];
        assert_eq!(p.well_formed(), Err(MalformedPost("empty prompt answer")));

        let mut p = profile("Ada");
        p.prompts = vec![Prompt {
            id: 1,
            answer: "x".repeat(MAX_PROMPT_ANSWER + 1),
        }];
        assert_eq!(
            p.well_formed(),
            Err(MalformedPost("prompt answer too long"))
        );
    }

    #[test]
    fn a_prompt_must_come_from_the_catalogue() {
        let mut p = profile("Ada");
        p.prompts = vec![Prompt {
            id: 9999,
            answer: "A".into(),
        }];
        assert_eq!(p.well_formed(), Err(MalformedPost("unknown prompt")));
    }

    #[test]
    fn the_same_prompt_cannot_be_answered_twice() {
        let mut p = profile("Ada");
        p.prompts = vec![
            Prompt {
                id: 1,
                answer: "one".into(),
            },
            Prompt {
                id: 1,
                answer: "two".into(),
            },
        ];
        assert_eq!(
            p.well_formed(),
            Err(MalformedPost("the same prompt answered twice"))
        );
    }

    #[test]
    fn catalogue_ids_are_unique_and_stable() {
        let mut seen = std::collections::HashSet::new();
        for d in PROMPTS {
            assert!(seen.insert(d.id), "duplicate prompt id {}", d.id);
            assert!(!d.text.is_empty());
            assert!(!d.category.is_empty());
            assert_eq!(prompt_by_id(d.id).map(|x| x.text), Some(d.text));
        }
        assert!(
            PROMPTS.len() >= 12,
            "a catalogue this short would repeat across profiles"
        );
    }

    #[test]
    fn a_full_profile_stays_small_enough_to_replay_forever() {
        let p = Payload::Profile(Profile {
            display_name: "x".repeat(MAX_DISPLAY_NAME),
            bio: "x".repeat(MAX_BIO),
            age: 30,
            photos: vec![photo_of(MAX_PHOTOS_BYTES / MAX_PHOTOS); MAX_PHOTOS],
            prompts: PROMPTS[..MAX_PROMPTS]
                .iter()
                .map(|d| Prompt {
                    id: d.id,
                    answer: "x".repeat(MAX_PROMPT_ANSWER),
                })
                .collect(),
        });
        p.well_formed(PB).unwrap();
        let bytes = postcard::to_allocvec(&p).unwrap().len();
        assert!(bytes < 1_200_000, "a maximal profile is {bytes} bytes");
    }

    #[test]
    fn ages_outside_the_allowed_range_are_rejected() {
        let mut p = profile("Ada");
        p.age = MIN_AGE - 1;
        assert_eq!(p.well_formed(), Err(MalformedPost("age below the minimum")));
        p.age = MAX_AGE + 1;
        assert_eq!(p.well_formed(), Err(MalformedPost("age above the maximum")));
        p.age = MIN_AGE;
        p.well_formed().unwrap();
    }

    #[test]
    fn an_age_is_required_and_cannot_be_omitted() {
        let mut p = profile("Ada");
        p.age = 0;
        assert_eq!(p.well_formed(), Err(MalformedPost("age below the minimum")));
    }

    #[test]
    fn appending_the_variant_did_not_shift_the_others() {
        let expected = [
            (PostKind::Register, 0u8),
            (PostKind::CommitteeKeys, 1),
            (PostKind::LikeSubmission, 2),
            (PostKind::TripleRoundA, 3),
            (PostKind::TripleRoundB, 4),
            (PostKind::MatchShare, 5),
            (PostKind::Profile, 6),
        ];
        let samples = [
            Payload::Register(Register {
                signing_pk: [1u8; 32],
                dh_pk: [2u8; 32],
                sortition_pk: crate::sortition::SortitionPk([0u8; 32]),
            }),
            Payload::CommitteeKeys(CommitteeKeys {
                epoch: Epoch(1),
                member: MemberIdx(0),
                paillier_pk: PaillierPk(vec![0u8; PB]),
                hpke_pk: [3u8; 32],
                ticket: [0u8; 32],
            }),
            like(),
            round_a(),
            Payload::TripleRoundB(TripleRoundB {
                epoch: Epoch(1),
                pair_id: pid(),
                from: MemberIdx(2),
                to: MemberIdx(0),
                cross: PaillierCt(vec![0u8; 2 * PB]),
            }),
            Payload::MatchShare(MatchShare {
                epoch: Epoch(1),
                pair_id: pid(),
                member: MemberIdx(0),
                sealed_for_x: sealed_scalar(),
                sealed_for_y: sealed_scalar(),
            }),
            Payload::Profile(profile("Ada")),
        ];
        for (sample, (kind, tag)) in samples.iter().zip(expected) {
            assert_eq!(sample.kind(), kind);
            assert_eq!(
                postcard::to_allocvec(sample).unwrap()[0],
                tag,
                "discriminant moved for {:?}",
                kind
            );
        }
    }

    #[test]
    fn accessors_agree_with_variants() {
        assert_eq!(like().kind(), PostKind::LikeSubmission);
        assert_eq!(like().pair_id(), Some(pid()));
        assert_eq!(like().epoch(), Some(Epoch(1)));
        assert_eq!(like().member(), None);
        assert_eq!(round_a().member(), Some(MemberIdx(1)));

        let reg = Payload::Register(Register {
            signing_pk: [1u8; 32],
            dh_pk: [2u8; 32],
            sortition_pk: crate::sortition::SortitionPk([0u8; 32]),
        });
        assert_eq!(reg.pair_id(), None, "registration must not name a pair");
        assert_eq!(reg.epoch(), None);
    }

    #[test]
    fn post_length_does_not_depend_on_secrets() {
        let a = postcard::to_allocvec(&like()).unwrap();
        let mut other = like();
        if let Payload::LikeSubmission(ref mut l) = other {
            l.shares[0].ct = vec![0xFF; SealedBox::SEALED_SCALAR_CT_LEN];
        }
        let b = postcard::to_allocvec(&other).unwrap();
        assert_eq!(a.len(), b.len());
    }

    #[test]
    fn match_share_addresses_both_roles() {
        let ms = MatchShare {
            epoch: Epoch(1),
            pair_id: pid(),
            member: MemberIdx(0),
            sealed_for_x: SealedBox {
                enc: [1u8; 32],
                ct: vec![1u8; 32],
            },
            sealed_for_y: SealedBox {
                enc: [2u8; 32],
                ct: vec![2u8; 32],
            },
        };
        assert_eq!(ms.for_role(Role::X).enc, [1u8; 32]);
        assert_eq!(ms.for_role(Role::Y).enc, [2u8; 32]);
        assert_ne!(ms.for_role(Role::X), ms.for_role(Role::Y));
    }

    #[test]
    fn realistic_post_sizes() {
        let a = postcard::to_allocvec(&round_a()).unwrap();
        assert!(a.len() > 2 * 2 * PB, "round A carries two full ciphertexts");
        let l = postcard::to_allocvec(&like()).unwrap();
        assert!(
            l.len() < 512,
            "a like submission should stay small, got {}",
            l.len()
        );
    }
}
