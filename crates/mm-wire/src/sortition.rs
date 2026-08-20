// Sortition

use crate::ids::{Epoch, UserId};
use curve25519_dalek::constants::RISTRETTO_BASEPOINT_POINT;
use curve25519_dalek::ristretto::{CompressedRistretto, RistrettoPoint};
use curve25519_dalek::scalar::Scalar;
use rand::{CryptoRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};

const CTX_H1: &[u8] = b"matchmaking.v1 sortition-h1";
const CTX_CHALLENGE: &[u8] = b"matchmaking.v1 sortition-dleq-challenge";
const CTX_SORTITION_KEY: &str = "matchmaking.v1 sortition-secret";

// A user's long-term sortition public key, published at registration
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SortitionPk(pub [u8; 32]);

impl std::fmt::Debug for SortitionPk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SortitionPk({})", hex::encode(&self.0[..6]))
    }
}

// The secret behind it. Derived from the device master, never published
pub struct SortitionSecret(Scalar);

impl SortitionSecret {
    // Derive from the device's master secret
    pub fn from_master(master: &[u8; 32]) -> SortitionSecret {
        let wide = {
            let mut h = Sha512::new();
            h.update(blake3::derive_key(CTX_SORTITION_KEY, master));
            let out = h.finalize();
            let mut w = [0u8; 64];
            w.copy_from_slice(&out);
            w
        };
        SortitionSecret(Scalar::from_bytes_mod_order_wide(&wide))
    }

    pub fn public(&self) -> SortitionPk {
        SortitionPk((self.0 * RISTRETTO_BASEPOINT_POINT).compress().to_bytes())
    }
}

// H1 for an epoch - the seed mapped into the group
pub fn h1(seed: &[u8; 32]) -> RistrettoPoint {
    let mut h = Sha512::new();
    h.update(CTX_H1);
    h.update(seed);
    RistrettoPoint::from_hash(h)
}

// A ticket with its proof of ownership
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ticket {
    pub ticket: [u8; 32],
    pub a: [u8; 32],
    pub b: [u8; 32],
    pub z: [u8; 32],
}

impl std::fmt::Debug for Ticket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Ticket({})", hex::encode(&self.ticket[..6]))
    }
}

fn challenge(
    h1: &RistrettoPoint,
    pk: &RistrettoPoint,
    ticket: &RistrettoPoint,
    a: &RistrettoPoint,
    b: &RistrettoPoint,
) -> Scalar {
    let mut h = Sha512::new();
    h.update(CTX_CHALLENGE);
    h.update(RISTRETTO_BASEPOINT_POINT.compress().as_bytes());
    h.update(h1.compress().as_bytes());
    h.update(pk.compress().as_bytes());
    h.update(ticket.compress().as_bytes());
    h.update(a.compress().as_bytes());
    h.update(b.compress().as_bytes());
    let out = h.finalize();
    let mut wide = [0u8; 64];
    wide.copy_from_slice(&out);
    Scalar::from_bytes_mod_order_wide(&wide)
}

// Draw this epoch's ticket and prove it
pub fn draw<R: RngCore + CryptoRng>(
    secret: &SortitionSecret,
    seed: &[u8; 32],
    rng: &mut R,
) -> Ticket {
    let h1 = h1(seed);
    let pk = secret.0 * RISTRETTO_BASEPOINT_POINT;
    let ticket = secret.0 * h1;

    let r = Scalar::random(rng);
    let a = r * RISTRETTO_BASEPOINT_POINT;
    let b = r * h1;
    let c = challenge(&h1, &pk, &ticket, &a, &b);
    let z = r + c * secret.0;

    Ticket {
        ticket: ticket.compress().to_bytes(),
        a: a.compress().to_bytes(),
        b: b.compress().to_bytes(),
        z: z.to_bytes(),
    }
}

// Check a ticket against the public key it claims to come from
pub fn verify(ticket: &Ticket, pk: &SortitionPk, seed: &[u8; 32]) -> Result<(), TicketError> {
    let h1 = h1(seed);
    let pk_pt = decompress(&pk.0).ok_or(TicketError::MalformedKey)?;
    let t = decompress(&ticket.ticket).ok_or(TicketError::MalformedTicket)?;
    let a = decompress(&ticket.a).ok_or(TicketError::MalformedProof)?;
    let b = decompress(&ticket.b).ok_or(TicketError::MalformedProof)?;
    let z = Option::<Scalar>::from(Scalar::from_canonical_bytes(ticket.z))
        .ok_or(TicketError::MalformedProof)?;

    let c = challenge(&h1, &pk_pt, &t, &a, &b);

    if z * RISTRETTO_BASEPOINT_POINT != a + c * pk_pt {
        return Err(TicketError::ProofFailed);
    }
    if z * h1 != b + c * t {
        return Err(TicketError::ProofFailed);
    }
    Ok(())
}

fn decompress(bytes: &[u8; 32]) -> Option<RistrettoPoint> {
    CompressedRistretto(*bytes).decompress()
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum TicketError {
    #[error("the registered sortition key is not a valid group element")]
    MalformedKey,
    #[error("the ticket is not a valid group element")]
    MalformedTicket,
    #[error("the proof is malformed")]
    MalformedProof,
    #[error("the proof does not show this ticket was drawn with that key")]
    ProofFailed,
}

// When epochs begin. Read from the board so every client shares a calendar
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EpochSchedule {
    pub genesis_ms: u64,
    pub duration_ms: u64,
}

impl EpochSchedule {
    pub fn epoch_at(&self, board_ms: u64) -> Epoch {
        if self.duration_ms == 0 || board_ms <= self.genesis_ms {
            return Epoch(0);
        }
        Epoch((board_ms - self.genesis_ms) / self.duration_ms)
    }

    pub fn start_ms(&self, epoch: Epoch) -> u64 {
        self.genesis_ms
            .saturating_add(epoch.0.saturating_mul(self.duration_ms))
    }
}

/// The record whose hash seeds an epoch: the last one posted *before* the epoch began
pub fn anchor_for(
    records: &[crate::envelope::BoardRecord],
    schedule: &EpochSchedule,
    epoch: Epoch,
) -> Anchor {
    let start = schedule.start_ms(epoch);
    match records.iter().rev().find(|r| r.posted_at_ms < start) {
        Some(r) => Anchor {
            seq: r.seq + 1,
            hash: r.hash.0,
        },

        None => Anchor {
            seq: 0,
            hash: crate::envelope::ChainHash::genesis().0,
        },
    }
}

// Where an epoch's randomness comes from, and the cut-off for entering it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    // Registrations at or after this sequence number cannot enter the draw
    pub seq: u64,
    pub hash: [u8; 32],
}

// One entrant in the draw
#[derive(Clone, Copy, Debug)]
pub struct Entrant {
    pub user: UserId,
    pub pk: SortitionPk,
    pub ticket: Ticket,
    // Board sequence number of this user's registration
    pub registered_at_seq: u64,
}

// How a draw is parameterised
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrawParams {
    pub committee_size: usize,
    // Below this many valid entrants, no committee is formed at all
    pub min_entrants: usize,
}

impl DrawParams {
    // Twice the committee, so at least half of those present are not serving
    pub fn new(committee_size: usize) -> DrawParams {
        DrawParams {
            committee_size,
            min_entrants: committee_size * 2,
        }
    }

    fn floor(&self) -> usize {
        self.min_entrants.max(self.committee_size)
    }
}

// Run the draw - admit, verify, sort ascending, take the lowest
pub fn select(
    entrants: &[Entrant],
    anchor: &Anchor,
    seed: &[u8; 32],
    params: &DrawParams,
) -> Option<Vec<UserId>> {
    let mut valid: Vec<&Entrant> = entrants
        .iter()
        .filter(|e| e.registered_at_seq < anchor.seq)
        .filter(|e| verify(&e.ticket, &e.pk, seed).is_ok())
        .collect();

    if valid.len() < params.floor() {
        return None;
    }

    valid.sort_by(|x, y| {
        x.ticket
            .ticket
            .cmp(&y.ticket.ticket)
            .then(x.user.0.cmp(&y.user.0))
    });
    valid.dedup_by(|x, y| x.user == y.user);
    if valid.len() < params.floor() {
        return None;
    }
    Some(
        valid[..params.committee_size]
            .iter()
            .map(|e| e.user)
            .collect(),
    )
}

// The seat a user holds, or None if they were not drawn
pub fn seat_of(committee: &[UserId], user: &UserId) -> Option<u8> {
    committee.iter().position(|u| u == user).map(|i| i as u8)
}

// Derive an epoch seed from the board's own history
pub fn epoch_seed(epoch: Epoch, anchor_hash: &[u8; 32]) -> [u8; 32] {
    let mut h = blake3::Hasher::new_derive_key("matchmaking.v1 sortition-epoch-seed");
    h.update(&epoch.0.to_le_bytes());
    h.update(anchor_hash);
    *h.finalize().as_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    fn rng() -> rand_chacha::ChaCha20Rng {
        rand_chacha::ChaCha20Rng::seed_from_u64(9)
    }

    fn user(n: u8) -> (UserId, SortitionSecret, SortitionPk) {
        let s = SortitionSecret::from_master(&[n; 32]);
        let pk = s.public();
        (UserId([n; 32]), s, pk)
    }

    fn seed(n: u8) -> [u8; 32] {
        [n; 32]
    }

    #[test]
    fn a_ticket_verifies_against_its_own_key() {
        let (_, sk, pk) = user(1);
        let t = draw(&sk, &seed(7), &mut rng());
        assert_eq!(verify(&t, &pk, &seed(7)), Ok(()));
    }

    #[test]
    fn a_ticket_does_not_verify_against_someone_elses_key() {
        let (_, sk, _) = user(1);
        let (_, _, other_pk) = user(2);
        let t = draw(&sk, &seed(7), &mut rng());
        assert_eq!(
            verify(&t, &other_pk, &seed(7)),
            Err(TicketError::ProofFailed)
        );
    }

    #[test]
    fn a_stolen_ticket_cannot_be_claimed() {
        let (_, lucky_sk, lucky_pk) = user(1);
        let (_, _, thief_pk) = user(2);
        let stolen = draw(&lucky_sk, &seed(7), &mut rng());

        assert_eq!(verify(&stolen, &lucky_pk, &seed(7)), Ok(()));
        assert_eq!(
            verify(&stolen, &thief_pk, &seed(7)),
            Err(TicketError::ProofFailed),
            "a ticket is bound to the key that drew it"
        );
    }

    #[test]
    fn a_ticket_is_bound_to_its_epoch_seed() {
        let (_, sk, pk) = user(1);
        let t = draw(&sk, &seed(7), &mut rng());
        assert_eq!(
            verify(&t, &pk, &seed(8)),
            Err(TicketError::ProofFailed),
            "last epoch's ticket must not carry over"
        );
    }

    #[test]
    fn tampering_with_any_part_of_the_proof_fails() {
        let (_, sk, pk) = user(1);
        let good = draw(&sk, &seed(7), &mut rng());

        for field in 0..4 {
            let mut t = good;
            let target = match field {
                0 => &mut t.ticket,
                1 => &mut t.a,
                2 => &mut t.b,
                _ => &mut t.z,
            };
            target[0] ^= 1;
            assert!(
                verify(&t, &pk, &seed(7)).is_err(),
                "field {field} went unchecked"
            );
        }
    }

    #[test]
    fn a_non_canonical_scalar_is_refused() {
        let (_, sk, pk) = user(1);
        let mut t = draw(&sk, &seed(7), &mut rng());
        t.z = [0xFF; 32];
        assert_eq!(verify(&t, &pk, &seed(7)), Err(TicketError::MalformedProof));
    }

    #[test]
    fn garbage_points_are_rejected_not_panicked_on() {
        let (_, sk, pk) = user(1);
        let mut t = draw(&sk, &seed(7), &mut rng());
        t.ticket = [0xAA; 32];
        assert!(matches!(
            verify(&t, &pk, &seed(7)),
            Err(TicketError::MalformedTicket) | Err(TicketError::ProofFailed)
        ));
        assert_eq!(
            verify(
                &draw(&sk, &seed(7), &mut rng()),
                &SortitionPk([0xAA; 32]),
                &seed(7)
            ),
            Err(TicketError::MalformedKey)
        );
    }

    #[test]
    fn a_ticket_cannot_be_redrawn_for_a_better_one() {
        let (_, sk, _) = user(1);
        let a = draw(&sk, &seed(7), &mut rng());
        let b = draw(
            &sk,
            &seed(7),
            &mut rand_chacha::ChaCha20Rng::seed_from_u64(999),
        );
        assert_eq!(
            a.ticket, b.ticket,
            "the draw must not depend on the prover's randomness"
        );
        assert_ne!(a.a, b.a);
    }

    #[test]
    fn a_new_epoch_redraws_everybody() {
        let (_, sk, _) = user(1);
        assert_ne!(
            draw(&sk, &seed(7), &mut rng()).ticket,
            draw(&sk, &seed(8), &mut rng()).ticket
        );
    }

    #[test]
    fn different_people_draw_different_tickets() {
        let s = seed(7);
        let a = draw(&user(1).1, &s, &mut rng()).ticket;
        let b = draw(&user(2).1, &s, &mut rng()).ticket;
        assert_ne!(a, b);
    }

    fn loose() -> DrawParams {
        DrawParams {
            committee_size: 3,
            min_entrants: 3,
        }
    }

    fn anchor(seq: u64) -> Anchor {
        Anchor {
            seq,
            hash: [1u8; 32],
        }
    }

    fn entrants(n: u8, s: &[u8; 32]) -> Vec<Entrant> {
        (1..=n)
            .map(|i| {
                let (user, sk, pk) = user(i);
                Entrant {
                    user,
                    pk,
                    ticket: draw(&sk, s, &mut rng()),
                    registered_at_seq: 0,
                }
            })
            .collect()
    }

    #[test]
    fn the_lowest_tickets_serve() {
        let s = seed(7);
        let es = entrants(8, &s);
        let picked = select(&es, &anchor(100), &s, &loose()).expect("enough entrants");

        let mut sorted: Vec<&Entrant> = es.iter().collect();
        sorted.sort_by_key(|e| e.ticket.ticket);
        let expected: Vec<UserId> = sorted[..3].iter().map(|e| e.user).collect();
        assert_eq!(picked, expected);
    }

    #[test]
    fn every_participant_computes_the_same_committee() {
        let s = seed(7);
        let mut es = entrants(8, &s);
        let a = select(&es, &anchor(100), &s, &loose()).unwrap();
        es.reverse();
        let b = select(&es, &anchor(100), &s, &loose()).unwrap();
        es.swap(0, 5);
        let c = select(&es, &anchor(100), &s, &loose()).unwrap();
        assert_eq!(a, b);
        assert_eq!(a, c);
    }

    #[test]
    fn an_entrant_with_a_bad_proof_is_dropped_not_fatal() {
        let s = seed(7);
        let mut es = entrants(8, &s);
        es.sort_by_key(|e| e.ticket.ticket);
        let lowest = es[0].ticket;
        es[7].ticket = lowest;

        let picked =
            select(&es, &anchor(100), &s, &loose()).expect("the draw must survive one forgery");
        assert!(
            !picked.contains(&es[7].user),
            "a forged entry must not be seated"
        );
        assert_eq!(picked.len(), 3);
    }

    #[test]
    fn a_flood_of_forgeries_cannot_halt_the_draw() {
        let s = seed(7);
        let mut es = entrants(4, &s);
        for i in 0..50u8 {
            es.push(Entrant {
                user: UserId([200 + i % 50; 32]),
                pk: user(9).2,
                ticket: es[0].ticket,
                registered_at_seq: 0,
            });
        }
        assert!(
            select(&es, &anchor(100), &s, &loose()).is_some(),
            "invalid entries must not deny service"
        );
    }

    #[test]
    fn a_draw_with_exactly_enough_entrants_is_not_a_draw() {
        let s = seed(7);
        let es = entrants(3, &s);
        assert!(select(&es, &anchor(100), &s, &loose()).is_some());
        assert_eq!(
            select(&es, &anchor(100), &s, &DrawParams::new(3)),
            None,
            "with no more entrants than seats, nobody is being chosen"
        );
    }

    #[test]
    fn the_floor_defaults_to_twice_the_committee() {
        let s = seed(7);
        let p = DrawParams::new(3);
        assert_eq!(p.min_entrants, 6);
        assert_eq!(select(&entrants(5, &s), &anchor(100), &s, &p), None);
        assert!(select(&entrants(6, &s), &anchor(100), &s, &p).is_some());
    }

    #[test]
    fn entering_twice_does_not_help_reach_the_floor() {
        let s = seed(7);
        let mut es = entrants(4, &s);
        for _ in 0..4 {
            es.push(es[0]);
        }
        assert_eq!(
            select(&es, &anchor(100), &s, &DrawParams::new(3)),
            None,
            "eight entries from four people is still four people"
        );
    }

    #[test]
    fn too_few_valid_entrants_means_no_committee() {
        let s = seed(7);
        assert_eq!(select(&entrants(2, &s), &anchor(100), &s, &loose()), None);
        assert_eq!(select(&[], &anchor(100), &s, &loose()), None);
    }

    #[test]
    fn one_user_cannot_occupy_two_seats() {
        let s = seed(7);
        let mut es = entrants(3, &s);
        let dup = es[0];
        es.push(dup);
        es.push(dup);
        let picked = select(&es, &anchor(100), &s, &loose()).unwrap();
        let mut uniq = picked.clone();
        uniq.sort();
        uniq.dedup();
        assert_eq!(uniq.len(), 3, "seats must go to three distinct people");
    }

    #[test]
    fn a_key_registered_after_the_anchor_cannot_enter() {
        let s = seed(7);
        let mut es = entrants(6, &s);
        let mut best: Option<Entrant> = None;
        for i in 100..160u8 {
            let (_, sk, pk) = user(i);
            let e = Entrant {
                user: UserId([i; 32]),
                pk,
                ticket: draw(&sk, &s, &mut rng()),
                registered_at_seq: 200,
            };
            if best.map_or(true, |b| e.ticket.ticket < b.ticket.ticket) {
                best = Some(e);
            }
        }
        let grinder = best.unwrap();
        es.push(grinder);

        let mut sorted: Vec<&Entrant> = es.iter().collect();
        sorted.sort_by_key(|e| e.ticket.ticket);
        assert_eq!(sorted[0].user, grinder.user, "the grind should have worked");

        let picked = select(&es, &anchor(100), &s, &loose()).unwrap();
        assert!(
            !picked.contains(&grinder.user),
            "a key chosen after the seed was known must not be seated"
        );
    }

    #[test]
    fn registering_before_the_anchor_is_what_admits_you() {
        let s = seed(7);
        let mut es = entrants(3, &s);
        for e in es.iter_mut() {
            e.registered_at_seq = 99;
        }
        assert!(select(&es, &anchor(100), &s, &loose()).is_some());
        for e in es.iter_mut() {
            e.registered_at_seq = 100;
        }
        assert_eq!(select(&es, &anchor(100), &s, &loose()), None);
    }

    #[test]
    fn epochs_advance_on_board_time() {
        let sch = EpochSchedule {
            genesis_ms: 1_000,
            duration_ms: 100,
        };
        assert_eq!(sch.epoch_at(999), Epoch(0));
        assert_eq!(sch.epoch_at(1_000), Epoch(0));
        assert_eq!(sch.epoch_at(1_099), Epoch(0));
        assert_eq!(sch.epoch_at(1_100), Epoch(1));
        assert_eq!(sch.epoch_at(1_250), Epoch(2));
        assert_eq!(sch.start_ms(Epoch(2)), 1_200);
    }

    #[test]
    fn a_quiet_board_does_not_stall_the_calendar() {
        let sch = EpochSchedule {
            genesis_ms: 0,
            duration_ms: 3_600_000,
        };
        assert_eq!(sch.epoch_at(7_200_001), Epoch(2));
    }

    #[test]
    fn a_degenerate_schedule_does_not_divide_by_zero() {
        let sch = EpochSchedule {
            genesis_ms: 0,
            duration_ms: 0,
        };
        assert_eq!(sch.epoch_at(9_999), Epoch(0));
    }

    #[test]
    fn seats_are_ordered_and_stable() {
        let s = seed(7);
        let es = entrants(6, &s);
        let c = select(&es, &anchor(100), &s, &loose()).unwrap();
        assert_eq!(seat_of(&c, &c[0]), Some(0));
        assert_eq!(seat_of(&c, &c[2]), Some(2));
        assert_eq!(seat_of(&c, &UserId([200; 32])), None);
    }

    #[test]
    fn the_draw_is_spread_rather_than_favouring_early_registrations() {
        let mut counts = [0usize; 6];
        for e in 0..200u8 {
            let s = epoch_seed(Epoch(e as u64), &[e; 32]);
            let es = entrants(6, &s);
            for u in select(&es, &anchor(100), &s, &loose()).unwrap() {
                counts[(u.0[0] - 1) as usize] += 1;
            }
        }
        for (i, c) in counts.iter().enumerate() {
            assert!(
                *c > 60 && *c < 140,
                "user {i} drew {c} of 200, which is not a fair spread"
            );
        }
    }

    #[test]
    fn an_epoch_seed_is_fixed_by_its_anchor() {
        let a = epoch_seed(Epoch(1), &[3; 32]);
        assert_eq!(a, epoch_seed(Epoch(1), &[3; 32]));
        assert_ne!(a, epoch_seed(Epoch(2), &[3; 32]));
        assert_ne!(a, epoch_seed(Epoch(1), &[4; 32]));
    }

    #[test]
    fn a_registration_key_is_derived_and_stable() {
        let a = SortitionSecret::from_master(&[5; 32]).public();
        let b = SortitionSecret::from_master(&[5; 32]).public();
        assert_eq!(a, b);
        assert_ne!(a, SortitionSecret::from_master(&[6; 32]).public());
    }
}
