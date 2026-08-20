// Following the draw

use crate::identity::Identity;
use mm_wire::envelope::{BoardRecord, ChainHash};
use mm_wire::ids::{Epoch, UserId};
use mm_wire::payload::{Payload, SortitionTicket};
use mm_wire::sortition::{
    draw, epoch_seed, select, Anchor, DrawParams, Entrant, EpochSchedule, SortitionPk, Ticket,
};
use rand::{CryptoRng, RngCore};
use std::collections::{BTreeMap, HashMap};

// What this device should be doing about the committee right now
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Duty {
    // Not drawn this epoch
    None,
    // Drawn, holding this seat
    Serve { epoch: Epoch, seat: u8 },
}

pub struct SortitionTracker {
    schedule: EpochSchedule,
    params: DrawParams,
    // Sortition key and the sequence number it was registered at
    registrations: HashMap<UserId, (SortitionPk, u64)>,
    // First ticket per user per epoch
    tickets: BTreeMap<u64, HashMap<UserId, Ticket>>,
    anchors: BTreeMap<u64, Anchor>,
    // The record before the one being processed, for anchoring
    previous: Option<(u64, [u8; 32])>,
    latest_board_ms: u64,
}

impl SortitionTracker {
    pub fn new(schedule: EpochSchedule, params: DrawParams) -> SortitionTracker {
        SortitionTracker {
            schedule,
            params,
            registrations: HashMap::new(),
            tickets: BTreeMap::new(),
            anchors: BTreeMap::new(),
            previous: None,
            latest_board_ms: 0,
        }
    }

    pub fn schedule(&self) -> EpochSchedule {
        self.schedule
    }

    pub fn params(&self) -> DrawParams {
        self.params
    }

    pub fn entrant_count(&self, epoch: Epoch) -> usize {
        self.entrants(epoch).len()
    }

    pub fn board_epoch(&self) -> Epoch {
        self.schedule.epoch_at(self.latest_board_ms)
    }

    pub fn latest_board_ms(&self) -> u64 {
        self.latest_board_ms
    }

    pub fn on_record(&mut self, rec: &BoardRecord) {
        let epoch = self.schedule.epoch_at(rec.posted_at_ms);

        // First record of an epoch pins that epoch's anchor to whatever came before it
        self.anchors
            .entry(epoch.0)
            .or_insert_with(|| match self.previous {
                Some((seq, hash)) => Anchor { seq: seq + 1, hash },
                None => Anchor {
                    seq: 0,
                    hash: ChainHash::genesis().0,
                },
            });

        match &rec.post.payload {
            Payload::Register(reg) => {
                let user = UserId::from_verifying_key(&reg.signing_pk);
                self.registrations
                    .entry(user)
                    .or_insert((reg.sortition_pk, rec.seq));
            }
            Payload::SortitionTicket(SortitionTicket {
                epoch: declared,
                ticket,
            }) => {
                if declared.0 == epoch.0 + 1 {
                    let author = UserId::from_verifying_key(&rec.post.author);
                    self.tickets
                        .entry(declared.0)
                        .or_default()
                        .entry(author)
                        .or_insert(*ticket);
                }
            }
            _ => {}
        }

        self.previous = Some((rec.seq, rec.hash.0));
        self.latest_board_ms = self.latest_board_ms.max(rec.posted_at_ms);
    }

    pub fn note_board_time(&mut self, board_now_ms: u64, board_len: u64) {
        self.latest_board_ms = self.latest_board_ms.max(board_now_ms);

        let seen = self.previous.map_or(0, |(seq, _)| seq + 1);
        if seen < board_len {
            return;
        }

        let epoch = self.schedule.epoch_at(board_now_ms);
        self.anchors
            .entry(epoch.0)
            .or_insert_with(|| match self.previous {
                Some((seq, hash)) => Anchor { seq: seq + 1, hash },
                None => Anchor {
                    seq: 0,
                    hash: ChainHash::genesis().0,
                },
            });
    }

    // Entrants excluded because they registered after this epoch's anchor
    pub fn entrants_registered_too_late(&self, epoch: Epoch) -> usize {
        let Some(anchor) = self.draw_anchor(epoch) else {
            return 0;
        };
        self.entrants(epoch)
            .iter()
            .filter(|e| e.registered_at_seq >= anchor.seq)
            .count()
    }

    pub fn anchor(&self, epoch: Epoch) -> Option<Anchor> {
        self.anchors.get(&epoch.0).copied()
    }

    // The anchor an epoch's draw runs against, the boundary one epoch earlier
    pub fn draw_anchor(&self, epoch: Epoch) -> Option<Anchor> {
        self.anchors.get(&epoch.0.checked_sub(1)?).copied()
    }

    pub fn seed(&self, epoch: Epoch) -> Option<[u8; 32]> {
        Some(epoch_seed(epoch, &self.draw_anchor(epoch)?.hash))
    }

    // Everyone who validly entered this epoch's draw
    pub fn entrants(&self, epoch: Epoch) -> Vec<Entrant> {
        let Some(tickets) = self.tickets.get(&epoch.0) else {
            return Vec::new();
        };
        tickets
            .iter()
            .filter_map(|(user, ticket)| {
                let (pk, seq) = self.registrations.get(user)?;
                Some(Entrant {
                    user: *user,
                    pk: *pk,
                    ticket: *ticket,
                    registered_at_seq: *seq,
                })
            })
            .collect()
    }

    // Run the draw for an epoch
    pub fn committee(&self, epoch: Epoch) -> Option<Vec<UserId>> {
        let anchor = self.draw_anchor(epoch)?;
        let seed = self.seed(epoch)?;
        select(&self.entrants(epoch), &anchor, &seed, &self.params)
    }

    // The committee that will serve next
    pub fn next_committee(&self) -> Option<Vec<UserId>> {
        self.committee(self.next_epoch())
    }

    // The epoch tickets are currently being posted for
    pub fn next_epoch(&self) -> Epoch {
        Epoch(self.board_epoch().0 + 1)
    }

    // What this device should do about the current epoch
    pub fn duty_for(&self, me: &UserId) -> Duty {
        self.duty_at(self.board_epoch(), me)
    }

    // Duty for the epoch about to begin
    pub fn next_duty_for(&self, me: &UserId) -> Duty {
        self.duty_at(self.next_epoch(), me)
    }

    pub fn duty_at(&self, epoch: Epoch, me: &UserId) -> Duty {
        match self.committee(epoch) {
            Some(c) => match c.iter().position(|u| u == me) {
                Some(i) => Duty::Serve {
                    epoch,
                    seat: i as u8,
                },
                None => Duty::None,
            },
            None => Duty::None,
        }
    }

    // Whether this device has already entered a given epoch
    pub fn has_entered(&self, epoch: Epoch, me: &UserId) -> bool {
        self.tickets
            .get(&epoch.0)
            .map_or(false, |t| t.contains_key(me))
    }

    // Draw a ticket for an epoch, if there is anything to draw against
    pub fn draw_for<R: RngCore + CryptoRng>(
        &self,
        identity: &Identity,
        epoch: Epoch,
        rng: &mut R,
    ) -> Option<Payload> {
        let seed = self.seed(epoch)?;
        let ticket = draw(&identity.sortition_secret(), &seed, rng);
        Some(Payload::SortitionTicket(SortitionTicket { epoch, ticket }))
    }

    // Epochs that have at least one record, oldest first
    pub fn known_epochs(&self) -> Vec<Epoch> {
        self.anchors.keys().map(|e| Epoch(*e)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use mm_wire::envelope::SignedPost;
    use mm_wire::payload::COMMITTEE_SIZE;
    use rand::SeedableRng;

    fn rng() -> rand_chacha::ChaCha20Rng {
        rand_chacha::ChaCha20Rng::seed_from_u64(4)
    }

    fn schedule() -> EpochSchedule {
        EpochSchedule {
            genesis_ms: 1_000_000,
            duration_ms: 10_000,
        }
    }

    fn ident(n: u8) -> Identity {
        Identity::from_master(&[n; 32])
    }

    // Build a record at a chosen board time, chaining from the last one
    struct Board {
        seq: u64,
        head: ChainHash,
        records: Vec<BoardRecord>,
    }

    impl Board {
        fn new() -> Board {
            Board {
                seq: 0,
                head: ChainHash::genesis(),
                records: Vec::new(),
            }
        }
        fn post(&mut self, at_ms: u64, sk: &SigningKey, payload: Payload) -> BoardRecord {
            let rec =
                BoardRecord::append(&self.head, self.seq, at_ms, SignedPost::sign(sk, payload));
            self.seq += 1;
            self.head = rec.hash;
            self.records.push(rec.clone());
            rec
        }
    }

    fn tracker() -> SortitionTracker {
        SortitionTracker::new(
            schedule(),
            DrawParams {
                committee_size: COMMITTEE_SIZE,
                min_entrants: COMMITTEE_SIZE,
            },
        )
    }

    #[test]
    fn the_first_record_of_an_epoch_pins_its_anchor() {
        let mut b = Board::new();
        let mut t = tracker();
        let a = ident(1);

        let r0 = b.post(1_000_000, a.signing_key(), a.registration());
        let r1 = b.post(1_005_000, a.signing_key(), a.registration());

        let r2 = b.post(1_010_500, a.signing_key(), a.registration());
        for r in [&r0, &r1, &r2] {
            t.on_record(r);
        }

        assert_eq!(t.anchor(Epoch(0)).unwrap().hash, ChainHash::genesis().0);
        let anchor1 = t.anchor(Epoch(1)).unwrap();
        assert_eq!(
            anchor1.hash, r1.hash.0,
            "epoch 1 anchors on the last record before it"
        );
        assert_eq!(anchor1.seq, r1.seq + 1);
    }

    #[test]
    fn a_later_record_cannot_move_a_settled_anchor() {
        let mut b = Board::new();
        let mut t = tracker();
        let a = ident(1);
        let r0 = b.post(1_005_000, a.signing_key(), a.registration());
        let r1 = b.post(1_010_500, a.signing_key(), a.registration());
        let r2 = b.post(1_011_000, a.signing_key(), a.registration());
        for r in [&r0, &r1, &r2] {
            t.on_record(r);
        }
        assert_eq!(t.anchor(Epoch(1)).unwrap().hash, r0.hash.0);
    }

    #[test]
    fn an_empty_epoch_has_no_anchor_and_no_committee() {
        let mut b = Board::new();
        let mut t = tracker();
        let a = ident(1);
        let r = b.post(1_000_000, a.signing_key(), a.registration());
        t.on_record(&r);
        assert_eq!(t.anchor(Epoch(5)), None);
        assert_eq!(t.committee(Epoch(5)), None);
    }

    fn world(n: u8) -> (Board, SortitionTracker, Vec<Identity>) {
        let mut b = Board::new();
        let mut t = tracker();
        let ids: Vec<Identity> = (1..=n).map(ident).collect();

        for (i, id) in ids.iter().enumerate() {
            let r = b.post(1_000_000 + i as u64, id.signing_key(), id.registration());
            t.on_record(&r);
        }

        let opener = b.post(1_010_000, ids[0].signing_key(), ids[0].registration());
        t.on_record(&opener);

        let mut posts = Vec::new();
        for id in &ids {
            let p = t.draw_for(id, Epoch(2), &mut rng()).expect("anchor exists");
            posts.push((id.signing_key().clone(), p));
        }
        for (sk, p) in posts {
            let r = b.post(1_010_500, &sk, p);
            t.on_record(&r);
        }
        (b, t, ids)
    }

    #[test]
    fn a_committee_cannot_change_once_its_epoch_has_begun() {
        let mut b = Board::new();
        let mut t = tracker();
        let ids: Vec<Identity> = (1..=10).map(ident).collect();
        for (i, id) in ids.iter().enumerate() {
            let r = b.post(1_000_000 + i as u64, id.signing_key(), id.registration());
            t.on_record(&r);
        }
        let opener = b.post(1_010_000, ids[0].signing_key(), ids[0].registration());
        t.on_record(&opener);

        let mut early = Vec::new();
        for id in &ids[..6] {
            early.push((
                id.signing_key().clone(),
                t.draw_for(id, Epoch(2), &mut rng()).unwrap(),
            ));
        }
        for (sk, p) in early {
            let r = b.post(1_010_100, &sk, p);
            t.on_record(&r);
        }
        let decided = t.committee(Epoch(2)).expect("six is enough");

        let mut late = Vec::new();
        for id in &ids[6..] {
            late.push((
                id.signing_key().clone(),
                t.draw_for(id, Epoch(2), &mut rng()).unwrap(),
            ));
        }
        for (sk, p) in late {
            let r = b.post(1_020_500, &sk, p);
            t.on_record(&r);
        }

        assert_eq!(
            t.committee(Epoch(2)),
            Some(decided),
            "entry closed at the boundary; a serving committee is fixed"
        );
    }

    #[test]
    fn the_committee_for_the_next_epoch_is_known_before_it_starts() {
        let (_, t, ids) = world(6);
        assert_eq!(t.board_epoch(), Epoch(1));
        assert_eq!(t.next_epoch(), Epoch(2));

        let upcoming = t.next_committee().expect("already decided");
        assert_eq!(upcoming.len(), COMMITTEE_SIZE);

        let selected = ids
            .iter()
            .find(|i| upcoming.contains(&i.user_id()))
            .unwrap();
        assert!(matches!(
            t.next_duty_for(&selected.user_id()),
            Duty::Serve { .. }
        ));
        assert_eq!(
            t.duty_for(&selected.user_id()),
            Duty::None,
            "not serving yet"
        );
    }

    #[test]
    fn the_clock_does_not_settle_an_anchor_mid_replay() {
        let mut b = Board::new();
        let a = ident(1);
        for i in 0..6u64 {
            b.post(1_000_000 + i * 1_000, a.signing_key(), a.registration());
        }
        let full_len = b.records.len() as u64;

        let mut t = tracker();

        t.on_record(&b.records[0]);
        t.on_record(&b.records[1]);
        t.note_board_time(1_010_400, full_len);
        assert_eq!(
            t.anchor(Epoch(1)),
            None,
            "pinning here would exclude every later registration for the whole epoch"
        );

        for rec in &b.records[2..] {
            t.on_record(rec);
        }
        t.note_board_time(1_010_400, full_len);
        let anchor = t.anchor(Epoch(1)).expect("settled once caught up");
        assert_eq!(anchor.hash, b.records.last().unwrap().hash.0);
    }

    #[test]
    fn a_late_registration_is_reported_rather_than_looking_like_an_empty_board() {
        let (mut b, mut t, _) = world(6);
        let late = ident(210);
        let r = b.post(1_010_600, late.signing_key(), late.registration());
        t.on_record(&r);
        let p = t.draw_for(&late, Epoch(2), &mut rng()).unwrap();
        let r = b.post(1_010_700, late.signing_key(), p);
        t.on_record(&r);

        assert_eq!(
            t.entrants_registered_too_late(Epoch(2)),
            1,
            "the interface needs to say 'next epoch', not 'not enough people'"
        );
    }

    #[test]
    fn a_committee_is_drawn_and_everybody_computes_the_same_one() {
        let (b, t, _) = world(6);
        let c = t.committee(Epoch(2)).expect("six entrants is enough");
        assert_eq!(c.len(), COMMITTEE_SIZE);

        let mut fresh = tracker();
        for r in &b.records {
            fresh.on_record(r);
        }
        assert_eq!(fresh.committee(Epoch(2)), Some(c));
    }

    #[test]
    fn a_drawn_device_learns_its_seat_and_the_others_do_not() {
        let (_, t, ids) = world(6);
        let c = t.committee(Epoch(2)).unwrap();

        let mut serving = 0;
        for id in &ids {
            match t.duty_at(Epoch(2), &id.user_id()) {
                Duty::Serve { epoch, seat } => {
                    assert_eq!(epoch, Epoch(2));
                    assert_eq!(
                        c[seat as usize],
                        id.user_id(),
                        "the seat must be the right one"
                    );
                    serving += 1;
                }
                Duty::None => assert!(!c.contains(&id.user_id())),
            }
        }
        assert_eq!(serving, COMMITTEE_SIZE);
    }

    #[test]
    fn a_ticket_posted_outside_its_epoch_is_ignored() {
        let (mut b, mut t, _ids) = world(6);
        let outsider = ident(200);
        let r = b.post(1_000_500, outsider.signing_key(), outsider.registration());
        t.on_record(&r);

        let p = t.draw_for(&outsider, Epoch(2), &mut rng()).unwrap();
        let r = b.post(1_020_000, outsider.signing_key(), p);
        t.on_record(&r);

        assert!(
            !t.has_entered(Epoch(2), &outsider.user_id()),
            "entry closes when the epoch it names begins"
        );
        assert!(!t.committee(Epoch(2)).unwrap().contains(&outsider.user_id()));
    }

    #[test]
    fn a_user_who_registered_after_the_anchor_cannot_enter() {
        let (mut b, mut t, _) = world(6);
        let late = ident(201);
        let r = b.post(1_010_600, late.signing_key(), late.registration());
        t.on_record(&r);

        let p = t.draw_for(&late, Epoch(2), &mut rng()).unwrap();
        let r = b.post(1_010_700, late.signing_key(), p);
        t.on_record(&r);

        assert!(
            t.has_entered(Epoch(2), &late.user_id()),
            "the ticket is on the board"
        );
        assert!(
            !t.committee(Epoch(2)).unwrap().contains(&late.user_id()),
            "but a key chosen after the seed was known must not be seated"
        );
    }

    #[test]
    fn only_the_first_ticket_from_a_user_counts() {
        let (mut b, mut t, ids) = world(6);
        let before = t.committee(Epoch(2)).unwrap();

        let p = t
            .draw_for(
                &ids[0],
                Epoch(1),
                &mut rand_chacha::ChaCha20Rng::seed_from_u64(77),
            )
            .unwrap();
        let r = b.post(1_010_900, ids[0].signing_key(), p);
        t.on_record(&r);

        assert_eq!(
            t.committee(Epoch(2)),
            Some(before),
            "a resubmission must not change the draw"
        );
    }

    #[test]
    fn a_ticket_signed_by_someone_else_belongs_to_them_not_its_subject() {
        let (mut b, mut t, ids) = world(6);
        let seated = &ids[0];
        let thief = ident(202);
        let r = b.post(1_000_400, thief.signing_key(), thief.registration());
        t.on_record(&r);

        let stolen = t.draw_for(seated, Epoch(2), &mut rng()).unwrap();
        let r = b.post(1_010_800, thief.signing_key(), stolen);
        t.on_record(&r);

        assert!(t.has_entered(Epoch(2), &thief.user_id()));
        assert!(
            !t.committee(Epoch(2)).unwrap().contains(&thief.user_id()),
            "the proof does not verify against the thief's registered key"
        );
    }

    #[test]
    fn too_few_entrants_means_no_committee_rather_than_a_short_one() {
        let (_, t, _) = world(2);
        assert_eq!(t.committee(Epoch(2)), None);
    }

    #[test]
    fn the_committee_changes_between_epochs() {
        let (mut b, mut t, ids) = world(6);
        let first = t.committee(Epoch(2)).unwrap();

        let opener = b.post(1_020_000, ids[0].signing_key(), ids[0].registration());
        t.on_record(&opener);
        let mut posts = Vec::new();
        for id in &ids {
            posts.push((
                id.signing_key().clone(),
                t.draw_for(id, Epoch(3), &mut rng()).unwrap(),
            ));
        }
        for (sk, p) in posts {
            let r = b.post(1_020_500, &sk, p);
            t.on_record(&r);
        }

        let second = t.committee(Epoch(3)).unwrap();
        assert_eq!(second.len(), COMMITTEE_SIZE);
        assert_ne!(
            first, second,
            "a new epoch redraws; identical committees would be suspicious"
        );
    }

    #[test]
    fn board_time_drives_the_epoch_not_the_local_clock() {
        let (_, t, _) = world(6);
        assert_eq!(t.board_epoch(), Epoch(1));
        assert_eq!(t.latest_board_ms(), 1_010_500);
    }

    #[test]
    fn drawing_is_impossible_before_an_epoch_has_an_anchor() {
        let t = tracker();
        assert!(
            t.draw_for(&ident(1), Epoch(3), &mut rng()).is_none(),
            "nothing posted in that epoch, so its seed is not settled"
        );
    }

    #[test]
    fn the_boards_clock_settles_an_anchor_on_a_quiet_board() {
        let mut b = Board::new();
        let mut t = tracker();
        let a = ident(1);
        let r = b.post(1_005_000, a.signing_key(), a.registration());
        t.on_record(&r);

        assert_eq!(
            t.anchor(Epoch(1)),
            None,
            "nothing has happened in epoch 1 yet"
        );

        t.note_board_time(1_010_400, 1);

        let anchor = t.anchor(Epoch(1)).expect("settled by time alone");
        assert_eq!(
            anchor.hash, r.hash.0,
            "still the last record before the epoch"
        );
        assert!(
            t.draw_for(&a, Epoch(1), &mut rng()).is_some(),
            "and a ticket can now be drawn"
        );
    }
}
