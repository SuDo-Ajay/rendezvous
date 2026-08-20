// Browser bindings

use mm_client::identity::{
    committee_paillier_seed, master_from_phrase, paillier_from_seed, word_candidates,
    wordlist_size as list_size, CommitteeIdentity, Identity, Keystore,
};
use mm_client::member::MemberEngine;
use mm_client::sortition::{Duty, SortitionTracker};
use mm_client::user::{Outcome, UserEngine};
use mm_wire::envelope::{Accepted, BoardRecord, ChainVerifier, SignedPost};
use mm_wire::ids::{Epoch, MemberIdx, PairId, PairScope, UserId};
use mm_wire::payload::{Profile, COMMITTEE_SIZE};
use mm_wire::sortition::{DrawParams, EpochSchedule};
use serde::Serialize;
use std::collections::VecDeque;
use wasm_bindgen::prelude::*;

fn err(e: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&e.to_string())
}

// Check a phrase without acting on it, so the UI can validate as it is typed
#[wasm_bindgen(js_name = validatePhrase)]
pub fn validate_phrase(phrase: &str) -> String {
    use mm_client::identity::IdentityError as E;
    #[derive(Serialize)]
    struct Out {
        ok: bool,
        kind: Option<&'static str>,
        error: Option<String>,
        word_index: Option<usize>,
    }
    let out = match master_from_phrase(phrase) {
        Ok(_) => Out {
            ok: true,
            kind: None,
            error: None,
            word_index: None,
        },
        Err(e) => {
            let (kind, idx) = match &e {
                E::UnknownWord(i) => ("unknown_word", Some(*i)),
                E::WrongWordCount(_) => ("word_count", None),
                E::TruncatedWordList => ("truncated_wordlist", None),
                _ => ("checksum", None),
            };
            Out {
                ok: false,
                kind: Some(kind),
                error: Some(e.to_string()),
                word_index: idx,
            }
        }
    };
    serde_json::to_string(&out).expect("infallible")
}

// Number of words in the list backing autocomplete and validation
#[wasm_bindgen(js_name = wordlistSize)]
pub fn wordlist_size() -> usize {
    list_size()
}

// Run a Paillier prime search
#[wasm_bindgen(js_name = derivePaillierPrimes)]
pub fn derive_paillier_primes(seed_hex: &str, paillier_bits: usize) -> Result<String, JsValue> {
    let seed = hex32(seed_hex)?;
    let sk = paillier_from_seed(&seed, paillier_bits);
    let (p, q) = sk.primes();
    #[derive(Serialize)]
    struct Out {
        p_hex: String,
        q_hex: String,
    }
    serde_json::to_string(&Out {
        p_hex: hex::encode(p.to_bytes_be()),
        q_hex: hex::encode(q.to_bytes_be()),
    })
    .map_err(err)
}

// Every prompt a person may answer, grouped by category
#[wasm_bindgen(js_name = promptCatalogue)]
pub fn prompt_catalogue() -> String {
    #[derive(Serialize)]
    struct Entry {
        id: u16,
        category: &'static str,
        text: &'static str,
    }
    let all: Vec<Entry> = mm_wire::payload::PROMPTS
        .iter()
        .map(|d| Entry {
            id: d.id,
            category: d.category,
            text: d.text,
        })
        .collect();
    serde_json::to_string(&all).expect("infallible")
}

// Autocomplete candidates for one word of a phrase being typed
#[wasm_bindgen(js_name = wordCandidates)]
pub fn word_candidates_js(prefix: &str) -> Vec<String> {
    word_candidates(prefix)
        .into_iter()
        .map(String::from)
        .collect()
}

// Accept either raw base64 or a data
fn strip_data_url(s: &str) -> &str {
    match s.find("base64,") {
        Some(i) => &s[i + 7..],
        None => s,
    }
}

fn photo_data_url(p: &mm_wire::payload::Photo) -> String {
    use base64::Engine;
    format!(
        "data:image/webp;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&p.webp)
    )
}

fn hex32(s: &str) -> Result<[u8; 32], JsValue> {
    let raw = hex::decode(s).map_err(|_| err("expected hex"))?;
    raw.try_into().map_err(|_| err("expected 32 bytes"))
}

#[derive(Serialize)]
struct RecordView {
    seq: u64,
    posted_at_ms: u64,
    kind: String,
    author_hex: String,
    pair_id_hex: Option<String>,
    bytes: usize,
    hash_hex: String,
    fresh: bool,
}

#[derive(Serialize)]
struct ChainStatusView {
    length: u64,
    head_hex: String,
    verified: bool,
}

fn view(rec: &BoardRecord, size: usize, fresh: bool) -> RecordView {
    RecordView {
        seq: rec.seq,
        posted_at_ms: rec.posted_at_ms,
        kind: format!("{:?}", rec.post.payload.kind()),
        author_hex: hex::encode(rec.post.author),
        pair_id_hex: rec.post.payload.pair_id().map(|p| hex::encode(p.0)),
        bytes: size,
        hash_hex: hex::encode(rec.hash.0),
        fresh,
    }
}

struct Feed {
    verifier: ChainVerifier,
    broken: Option<String>,
    length: u64,
}

impl Feed {
    fn new(paillier_bytes: usize) -> Feed {
        Feed {
            verifier: ChainVerifier::new(paillier_bytes),
            broken: None,
            length: 0,
        }
    }

    fn accept(&mut self, bytes: &[u8]) -> Result<(Option<BoardRecord>, RecordView), JsValue> {
        if let Some(why) = &self.broken {
            return Err(err(format!("chain already broken: {why}")));
        }
        let rec: BoardRecord = postcard::from_bytes(bytes).map_err(err)?;
        match self.verifier.accept(&rec) {
            Ok(Accepted::New) => {
                self.length = self.verifier.next_seq();
                let v = view(&rec, bytes.len(), true);
                Ok((Some(rec), v))
            }
            Ok(Accepted::Duplicate) => {
                self.length = self.verifier.next_seq();
                let v = view(&rec, bytes.len(), false);
                Ok((None, v))
            }
            Err(e) => {
                self.broken = Some(e.to_string());
                Err(err(e))
            }
        }
    }

    fn status(&self) -> ChainStatusView {
        ChainStatusView {
            length: self.length,
            head_hex: hex::encode(self.verifier.head().0),
            verified: self.broken.is_none(),
        }
    }
}

#[derive(Serialize)]
struct DirectoryEntry {
    user_id: String,
    display_name: String,
    bio: String,
    age: u8,
    photos: Vec<String>,
    prompts: Vec<PromptView>,
    reachable: bool,
    pair_id: Option<String>,
    state: String,
}

#[derive(Serialize)]
struct PromptView {
    id: u16,
    question: String,
    category: String,
    answer: String,
}

#[derive(Serialize)]
struct TimingView {
    protocol_us: Option<u64>,
    total_us: Option<u64>,
    prepare_us: u64,
    second_submission_us: Option<u64>,
    first_share_us: Option<u64>,
    straggler_us: Option<u64>,
    shares_seen: usize,
    reconnects: u32,
}

#[derive(Serialize)]
struct SortitionView {
    epoch: u64,
    entrants: usize,
    min_entrants: usize,
    committee_size: usize,
    committee_formed: bool,
    next_epoch: u64,
    next_entrants: usize,
    next_committee_formed: bool,
    next_seat: Option<u8>,
    entrants_too_late: usize,
    entered: bool,
    seat: Option<u8>,
    decisions_available: bool,
    epoch_ends_ms: u64,
}

#[derive(Serialize)]
struct CommitteeStatusView {
    member_index: u8,
    epoch: u64,
    roster_size: usize,
    roster_ready: bool,

    keys_ready: bool,
    is_de_owner: bool,
    pairs_served: usize,
    pairs_completed: usize,
    pairs: Vec<PairProgressView>,
}

#[derive(Serialize)]
struct PairProgressView {
    pair_id_hex: String,
    stage: u8,
}

#[wasm_bindgen]
pub struct WasmDevice {
    user: UserEngine,
    member: Option<MemberEngine>,
    duty: Option<u8>,
    feed: Feed,
    master: [u8; 32],
    epoch: u64,
    paillier_bytes: usize,
    // Posts produced while serving, waiting to be collected
    outbox: VecDeque<Vec<u8>>,
    // Follows the draw. Fed from the same records as everything else
    tracker: SortitionTracker,
    // The epoch whose committee this device is currently serving, if any
    serving_epoch: Option<u64>,
    // Verified history
    history: VecDeque<BoardRecord>,
}

const HISTORY_CAP: usize = 4096;

#[wasm_bindgen]
impl WasmDevice {
    #[wasm_bindgen(constructor)]

    pub fn new(
        master_hex: Option<String>,
        config_json: &str,
        paillier_bits: usize,
    ) -> Result<WasmDevice, JsValue> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Config {
            epoch_genesis_ms: u64,
            epoch_duration_ms: u64,
            #[serde(default)]
            min_entrants: Option<usize>,
        }
        let cfg: Config = serde_json::from_str(config_json).map_err(err)?;
        let schedule = EpochSchedule {
            genesis_ms: cfg.epoch_genesis_ms,
            duration_ms: cfg.epoch_duration_ms,
        };
        let params = DrawParams {
            committee_size: COMMITTEE_SIZE,
            min_entrants: cfg.min_entrants.unwrap_or(COMMITTEE_SIZE * 2),
        };
        let master: [u8; 32] = match &master_hex {
            Some(h) => hex32(h)?,
            None => {
                use rand::RngCore;
                let mut m = [0u8; 32];
                rand::rngs::OsRng.fill_bytes(&mut m);
                m
            }
        };
        Ok(WasmDevice {
            user: UserEngine::new(
                Identity::from_master(&master),
                Epoch(0),
                PairScope::Persistent,
            ),
            member: None,
            duty: None,
            tracker: SortitionTracker::new(schedule, params),
            serving_epoch: None,
            feed: Feed::new(paillier_bits / 8),
            master,
            epoch: 0,
            paillier_bytes: paillier_bits / 8,
            outbox: VecDeque::new(),
            history: VecDeque::new(),
        })
    }

    #[wasm_bindgen(js_name = noteBoardTime)]
    pub fn note_board_time(&mut self, board_now_ms: u64, board_len: u64) {
        self.tracker.note_board_time(board_now_ms, board_len);
        self.sync_epoch();
    }

    // Bring the user engine, and any duty, in line with the board's epoch
    fn sync_epoch(&mut self) {
        let epoch = self.tracker.board_epoch();
        if epoch.0 == self.epoch {
            return;
        }
        self.epoch = epoch.0;
        self.user.set_epoch(epoch);

        if self.serving_epoch.map_or(false, |e| e != epoch.0) {
            self.member = None;
            self.duty = None;
            self.serving_epoch = None;
            self.outbox.clear();
        }
    }

    // Restore from a 24 word recovery phrase
    #[wasm_bindgen(js_name = fromPhrase)]
    pub fn from_phrase(
        phrase: &str,
        config_json: &str,
        paillier_bits: usize,
    ) -> Result<WasmDevice, JsValue> {
        let master = master_from_phrase(phrase).map_err(err)?;
        WasmDevice::new(Some(hex::encode(master)), config_json, paillier_bits)
    }

    #[wasm_bindgen(js_name = recoveryPhrase)]
    pub fn recovery_phrase(&self) -> String {
        Identity::from_master(&self.master).recovery_phrase()
    }

    #[wasm_bindgen(js_name = keystoreJson)]
    pub fn keystore_json(&self) -> Result<String, JsValue> {
        Keystore {
            identity: Identity::from_master(&self.master),
            committee: None,
        }
        .to_json()
        .map_err(err)
    }

    #[wasm_bindgen(js_name = userId)]
    pub fn user_id(&self) -> String {
        hex::encode(self.user.identity().user_id().0)
    }

    #[wasm_bindgen]
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    #[wasm_bindgen(js_name = registrationPost)]
    pub fn registration_post(&self) -> Vec<u8> {
        postcard::to_allocvec(&self.user.registration()).expect("infallible")
    }

    // Publish or update a profile
    #[wasm_bindgen(js_name = profilePost)]
    pub fn profile_post(&self, profile_json: &str) -> Result<Vec<u8>, JsValue> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct In {
            display_name: String,
            #[serde(default)]
            bio: String,
            #[serde(default)]
            age: u8,
            #[serde(default)]
            photos: Vec<String>,
            #[serde(default)]
            prompts: Vec<mm_wire::payload::Prompt>,
        }
        let p: In = serde_json::from_str(profile_json).map_err(err)?;
        let payload = self
            .user
            .identity()
            .profile_post(Profile {
                display_name: p.display_name,
                bio: p.bio,
                age: p.age,
                photos: p
                    .photos
                    .iter()
                    .map(|b64| {
                        use base64::Engine;
                        let raw = base64::engine::general_purpose::STANDARD
                            .decode(strip_data_url(b64))
                            .map_err(|_| err("a photo is not valid base64"))?;
                        Ok(mm_wire::payload::Photo { webp: raw })
                    })
                    .collect::<Result<Vec<_>, JsValue>>()?,
                prompts: p.prompts,
            })
            .map_err(err)?;
        let post = SignedPost::sign(self.user.identity().signing_key(), payload);
        Ok(postcard::to_allocvec(&post).expect("infallible"))
    }

    // Like (true) or ignore (false). Returns the bytes to POST
    #[wasm_bindgen]
    pub fn submit(&mut self, peer_user_id_hex: &str, like: bool) -> Result<Vec<u8>, JsValue> {
        let id = UserId(hex32(peer_user_id_hex)?);
        let peer = self
            .user
            .peer(&id)
            .ok_or_else(|| err("that user has not registered on this board yet"))?;
        let (_, post) = self
            .user
            .submit(&peer, like, &mut rand::rngs::OsRng)
            .map_err(err)?;
        Ok(postcard::to_allocvec(&post).expect("infallible"))
    }

    #[wasm_bindgen(js_name = onRecord)]
    pub fn on_record(&mut self, bytes: &[u8]) -> Result<String, JsValue> {
        let (rec, v) = self.feed.accept(bytes)?;
        if let Some(rec) = rec {
            self.tracker.on_record(&rec);
            self.sync_epoch();
            self.user.on_record(&rec);
            if let Some(m) = self.member.as_mut() {
                let payloads = m.on_record(&rec, &mut rand::rngs::OsRng);
                for payload in payloads {
                    let post = SignedPost::sign(m.signing_key(), payload);
                    self.outbox
                        .push_back(postcard::to_allocvec(&post).expect("infallible"));
                }
            }
            if self.history.len() == HISTORY_CAP {
                self.history.pop_front();
            }
            self.history.push_back(rec);
        }
        serde_json::to_string(&v).map_err(err)
    }

    #[wasm_bindgen(js_name = takePost)]
    pub fn take_post(&mut self) -> Option<Vec<u8>> {
        self.outbox.pop_front()
    }

    #[wasm_bindgen(js_name = pendingPosts)]
    pub fn pending_posts(&self) -> usize {
        self.outbox.len()
    }

    #[wasm_bindgen(js_name = chainStatus)]
    pub fn chain_status(&self) -> String {
        serde_json::to_string(&self.feed.status()).expect("infallible")
    }

    #[wasm_bindgen(js_name = myProfile)]
    pub fn my_profile(&self) -> String {
        let Some(p) = self.user.own_profile() else {
            return "null".into();
        };
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Out<'a> {
            display_name: &'a str,
            bio: &'a str,
            age: u8,
            photos: Vec<String>,
            prompts: Vec<PromptView>,
        }
        serde_json::to_string(&Out {
            display_name: &p.display_name,
            bio: &p.bio,
            age: p.age,
            photos: p.photos.iter().map(photo_data_url).collect(),
            prompts: p
                .prompts
                .iter()
                .filter_map(|q| {
                    let def = mm_wire::payload::prompt_by_id(q.id)?;
                    Some(PromptView {
                        id: q.id,
                        question: def.text.to_string(),
                        category: def.category.to_string(),
                        answer: q.answer.clone(),
                    })
                })
                .collect(),
        })
        .expect("infallible")
    }

    #[wasm_bindgen(js_name = hasPublishedProfile)]
    pub fn has_published_profile(&self) -> bool {
        self.user.has_published_profile()
    }

    #[wasm_bindgen(js_name = rosterReady)]
    pub fn roster_ready(&self) -> bool {
        self.user.roster_complete()
    }

    // Everyone with a published profile, with their current pair state
    #[wasm_bindgen]
    pub fn directory(&self) -> String {
        let entries: Vec<DirectoryEntry> = self
            .user
            .directory()
            .into_iter()
            .map(|(id, p)| {
                let peer = self.user.peer(&id);
                let pair = peer.map(|pr| self.user.pair_id_for(&pr));
                let state = match pair.and_then(|pid| self.user.outcome(&pid)) {
                    Some(Outcome::Match) => "matched",
                    Some(Outcome::NoMatch) => "no_match",
                    Some(Outcome::Inconsistent(_)) => "error",
                    None => match pair {
                        Some(pid) if self.user.has_submitted(&pid) => "submitted",
                        _ => "undecided",
                    },
                };
                DirectoryEntry {
                    user_id: hex::encode(id.0),
                    display_name: p.display_name.clone(),
                    bio: p.bio.clone(),
                    age: p.age,
                    photos: p.photos.iter().map(photo_data_url).collect(),
                    prompts: p
                        .prompts
                        .iter()
                        .filter_map(|q| {
                            let def = mm_wire::payload::prompt_by_id(q.id)?;
                            Some(PromptView {
                                id: q.id,
                                question: def.text.to_string(),
                                category: def.category.to_string(),
                                answer: q.answer.clone(),
                            })
                        })
                        .collect(),
                    reachable: peer.is_some(),
                    pair_id: pair.map(|p| hex::encode(p.0)),
                    state: state.to_string(),
                }
            })
            .collect();
        serde_json::to_string(&entries).expect("infallible")
    }

    #[wasm_bindgen]
    pub fn timing(&self, pair_id_hex: &str) -> Result<String, JsValue> {
        let pid = PairId(hex32(pair_id_hex)?);
        let Some(l) = self.user.latency(&pid) else {
            return Ok("null".into());
        };
        let v = TimingView {
            protocol_us: l.protocol_us(),
            total_us: l.completed_us,
            prepare_us: l.prepare_us,
            second_submission_us: l.second_submission_us,
            first_share_us: l.first_share_us,
            straggler_us: match (l.first_share_us, l.last_share_us) {
                (Some(a), Some(b)) => Some(b.saturating_sub(a)),
                _ => None,
            },
            shares_seen: l.shares_seen,
            reconnects: l.reconnects,
        };
        serde_json::to_string(&v).map_err(err)
    }

    #[wasm_bindgen(js_name = noteReconnect)]
    pub fn note_reconnect(&mut self) {
        self.user.note_reconnect();
    }

    // The draw as the interface needs to show it
    #[wasm_bindgen(js_name = sortitionStatus)]
    pub fn sortition_status(&self) -> String {
        let epoch = self.tracker.board_epoch();
        let me = self.user.identity().user_id();
        let committee = self.tracker.committee(epoch);
        let seat = match self.tracker.duty_for(&me) {
            Duty::Serve { seat, .. } => Some(seat),
            Duty::None => None,
        };
        let next = self.tracker.next_epoch();
        let next_seat = match self.tracker.next_duty_for(&me) {
            Duty::Serve { seat, .. } => Some(seat),
            Duty::None => None,
        };
        serde_json::to_string(&SortitionView {
            epoch: epoch.0,
            entrants: self.tracker.entrant_count(epoch),
            next_epoch: next.0,
            next_entrants: self.tracker.entrant_count(next),
            next_committee_formed: self.tracker.next_committee().is_some(),
            next_seat,
            min_entrants: self.tracker.params().min_entrants,
            committee_size: self.tracker.params().committee_size,
            committee_formed: committee.is_some(),
            entrants_too_late: self.tracker.entrants_registered_too_late(epoch),
            entered: self.tracker.has_entered(next, &me),
            seat,
            decisions_available: self.user.roster_complete(),
            epoch_ends_ms: self.tracker.schedule().start_ms(Epoch(epoch.0 + 1)),
        })
        .expect("infallible")
    }

    #[wasm_bindgen(js_name = ticketPost)]
    pub fn ticket_post(&self) -> Option<Vec<u8>> {
        let epoch = self.tracker.next_epoch();
        let me = self.user.identity().user_id();
        if self.tracker.has_entered(epoch, &me) {
            return None;
        }
        let payload = self
            .tracker
            .draw_for(self.user.identity(), epoch, &mut rand::rngs::OsRng)?;
        let post = SignedPost::sign(self.user.identity().signing_key(), payload);
        Some(postcard::to_allocvec(&post).expect("infallible"))
    }

    #[wasm_bindgen(js_name = drawnSeat)]
    pub fn drawn_seat(&self) -> Option<u8> {
        match self.tracker.duty_for(&self.user.identity().user_id()) {
            Duty::Serve { seat, .. } => Some(seat),
            Duty::None => None,
        }
    }

    #[wasm_bindgen(js_name = upcomingSeat)]
    pub fn upcoming_seat(&self) -> Option<u8> {
        match self.tracker.next_duty_for(&self.user.identity().user_id()) {
            Duty::Serve { seat, .. } => Some(seat),
            Duty::None => None,
        }
    }

    // Seed for keys this device will need next epoch
    #[wasm_bindgen(js_name = upcomingCommitteeSeed)]
    pub fn upcoming_committee_seed(&self, member_index: u8) -> String {
        let identity = Identity::from_master(&self.master);
        hex::encode(committee_paillier_seed(
            &identity,
            Epoch(self.tracker.next_epoch().0),
            MemberIdx(member_index),
        ))
    }

    #[wasm_bindgen(js_name = stalePeers)]
    pub fn stale_peers(&self) -> Vec<String> {
        self.user
            .stale_pairs()
            .into_iter()
            .map(|(_, u)| hex::encode(u.0))
            .collect()
    }

    #[wasm_bindgen(js_name = isServing)]
    pub fn is_serving(&self) -> bool {
        self.duty.is_some()
    }

    #[wasm_bindgen(js_name = assignDuty)]
    pub fn assign_duty(&mut self, member_index: u8) {
        self.duty = Some(member_index);
    }

    #[wasm_bindgen(js_name = committeeStatus)]
    pub fn committee_status(&self) -> String {
        let Some(idx) = self.duty else {
            return "null".into();
        };
        let v = match self.member.as_ref() {
            None => CommitteeStatusView {
                member_index: idx,
                epoch: self.epoch,
                roster_size: 0,
                roster_ready: false,
                keys_ready: false,
                is_de_owner: false,
                pairs_served: 0,
                pairs_completed: 0,
                pairs: Vec::new(),
            },
            Some(m) => CommitteeStatusView {
                member_index: m.member().0,
                epoch: m.epoch().0,
                roster_size: m.roster_size(),
                roster_ready: m.roster_complete(),
                keys_ready: true,
                is_de_owner: m.is_de_owner(),
                pairs_served: m.pairs_tracked(),
                pairs_completed: m.pairs_completed(),
                pairs: m
                    .pair_progress()
                    .into_iter()
                    .map(|(id, stage)| PairProgressView {
                        pair_id_hex: hex::encode(id.0),
                        stage: stage as u8,
                    })
                    .collect(),
            },
        };
        serde_json::to_string(&v).expect("infallible")
    }

    #[wasm_bindgen(js_name = committeeSeed)]
    pub fn committee_seed(&self, member_index: u8) -> String {
        let identity = Identity::from_master(&self.master);
        hex::encode(committee_paillier_seed(
            &identity,
            Epoch(self.epoch),
            MemberIdx(member_index),
        ))
    }

    #[wasm_bindgen(js_name = installCommitteeKeys)]
    pub fn install_committee_keys(
        &mut self,
        member_index: u8,
        p_hex: &str,
        q_hex: &str,
        pool_size: usize,
    ) -> Result<String, JsValue> {
        use num_bigint::BigUint;
        let p = BigUint::from_bytes_be(&hex::decode(p_hex).map_err(|_| err("p is not hex"))?);
        let q = BigUint::from_bytes_be(&hex::decode(q_hex).map_err(|_| err("q is not hex"))?);
        let identity = Identity::from_master(&self.master);
        let committee = CommitteeIdentity::with_paillier(
            &identity,
            Epoch(self.epoch),
            MemberIdx(member_index),
            mm_core::paillier::SecretKey::from_primes(p, q),
        );
        let json = Keystore {
            identity,
            committee: Some(committee),
        }
        .to_json()
        .map_err(err)?;
        self.serve_on_committee(&json, pool_size)?;
        Ok(json)
    }

    #[wasm_bindgen(js_name = generateCommitteeKeys)]
    pub fn generate_committee_keys(
        &self,
        member_index: u8,
        paillier_bits: usize,
    ) -> Result<String, JsValue> {
        let identity = Identity::from_master(&self.master);
        let committee = CommitteeIdentity::derive(
            &identity,
            Epoch(self.epoch),
            MemberIdx(member_index),
            paillier_bits,
        );
        Keystore {
            identity,
            committee: Some(committee),
        }
        .to_json()
        .map_err(err)
    }

    #[wasm_bindgen(js_name = serveOnCommittee)]
    pub fn serve_on_committee(
        &mut self,
        keystore_json: &str,
        pool_size: usize,
    ) -> Result<(), JsValue> {
        let ks = Keystore::from_json(keystore_json).map_err(err)?;
        if ks.identity.user_id() != self.user.identity().user_id() {
            return Err(err("that keystore belongs to a different device"));
        }
        let committee = ks
            .committee
            .ok_or_else(|| err("that keystore has no committee keys"))?;
        if committee.epoch.0 != self.epoch {
            return Err(err(format!(
                "those keys are for epoch {}, this device is on epoch {}",
                committee.epoch.0, self.epoch
            )));
        }
        self.duty = Some(committee.member.0);
        self.serving_epoch = Some(committee.epoch.0);
        let mut engine = MemberEngine::new(
            committee,
            self.paillier_bytes,
            pool_size,
            &mut rand::rngs::OsRng,
        );

        engine.begin_replay();
        for rec in self.history.iter() {
            engine.on_record(rec, &mut rand::rngs::OsRng);
        }
        for payload in engine.end_replay(&mut rand::rngs::OsRng) {
            let post = SignedPost::sign(engine.signing_key(), payload);
            self.outbox
                .push_back(postcard::to_allocvec(&post).expect("infallible"));
        }
        self.member = Some(engine);
        Ok(())
    }

    #[wasm_bindgen(js_name = committeeAnnouncementPost)]
    pub fn committee_announcement_post(&self) -> Option<Vec<u8>> {
        let m = self.member.as_ref()?;
        let post = SignedPost::sign(m.signing_key(), m.announcement());
        Some(postcard::to_allocvec(&post).expect("infallible"))
    }

    #[wasm_bindgen(js_name = standDown)]
    pub fn stand_down(&mut self) {
        self.member = None;
        self.duty = None;
        self.serving_epoch = None;
        self.outbox.clear();
    }

    // Records retained for catching up a member engine
    #[wasm_bindgen(js_name = historyLen)]
    pub fn history_len(&self) -> usize {
        self.history.len()
    }
}
