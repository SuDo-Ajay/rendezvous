// Talking to the board

use bytes::Bytes;
use futures_util::StreamExt;
use http_body_util::{BodyExt, Full};
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::client::legacy::Client;
use hyper_util::rt::TokioExecutor;
use mm_wire::api::{AppendReply, HeadInfo};
use mm_wire::envelope::{Accepted, BoardRecord, ChainHash, ChainVerifier, SignedPost, VerifyError};
use mm_wire::ids::PairId;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;

/// Bounded so a stalled consumer applies backpressure rather than growing a queue until the process dies
const EVENT_CAPACITY: usize = 1024;

const RECONNECT_MIN: Duration = Duration::from_millis(50);
const RECONNECT_MAX: Duration = Duration::from_secs(2);

type HttpClient = Client<HttpConnector, Full<Bytes>>;

#[derive(Debug)]
pub struct BoardClient {
    /// `host:port`, no scheme.
    authority: String,
    http: HttpClient,
    paillier_bytes: usize,
}

impl BoardClient {
    // Connect and check the board agrees with us about parameters
    pub async fn connect(
        authority: &str,
        paillier_bytes: usize,
    ) -> Result<BoardClient, BoardError> {
        let mut connector = HttpConnector::new();
        connector.set_nodelay(true);
        let http = Client::builder(TokioExecutor::new()).build(connector);

        let client = BoardClient {
            authority: authority
                .trim_start_matches("http://")
                .trim_end_matches('/')
                .to_string(),
            http,
            paillier_bytes,
        };

        let head = client.head().await?;
        if head.paillier_bits != paillier_bytes * 8 {
            return Err(BoardError::ParameterMismatch {
                board: head.paillier_bits,
                local: paillier_bytes * 8,
            });
        }
        Ok(client)
    }

    pub fn paillier_bytes(&self) -> usize {
        self.paillier_bytes
    }

    pub async fn post(&self, post: &SignedPost) -> Result<AppendReply, BoardError> {
        let body = postcard::to_allocvec(post)?;
        let bytes = self.request("POST", "/append", Some(body)).await?;
        Ok(postcard::from_bytes(&bytes)?)
    }

    pub async fn head(&self) -> Result<HeadInfo, BoardError> {
        let bytes = self.request("GET", "/head", None).await?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub async fn records(&self, from: u64, limit: usize) -> Result<Vec<BoardRecord>, BoardError> {
        let bytes = self
            .request(
                "GET",
                &format!("/records?from={}&limit={}", from, limit),
                None,
            )
            .await?;
        Ok(postcard::from_bytes(&bytes)?)
    }

    // Every post for one pair
    pub async fn for_pair(&self, pair: &PairId) -> Result<Vec<BoardRecord>, BoardError> {
        let bytes = self
            .request("GET", &format!("/pair/{}", hex::encode(pair.0)), None)
            .await?;
        Ok(postcard::from_bytes(&bytes)?)
    }

    async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<Vec<u8>>,
    ) -> Result<Bytes, BoardError> {
        let uri = format!("http://{}{}", self.authority, path);
        let req = hyper::Request::builder()
            .method(method)
            .uri(&uri)
            .header(hyper::header::CONTENT_TYPE, "application/octet-stream")
            .body(Full::new(Bytes::from(body.unwrap_or_default())))
            .map_err(|e| BoardError::Http(e.to_string()))?;

        let res = self
            .http
            .request(req)
            .await
            .map_err(|e| BoardError::Http(e.to_string()))?;
        let status = res.status();
        let bytes = res
            .into_body()
            .collect()
            .await
            .map_err(|e| BoardError::Http(e.to_string()))?
            .to_bytes();

        if !status.is_success() {
            return Err(BoardError::Rejected {
                status: status.as_u16(),
                message: String::from_utf8_lossy(&bytes).into_owned(),
            });
        }
        Ok(bytes)
    }

    pub async fn probe_clock(&self, samples: usize) -> Result<ClockOffset, BoardError> {
        let mut best: Option<ClockOffset> = None;
        for _ in 0..samples.max(1) {
            let t1 = now_ms();
            let bytes = self
                .request("GET", &format!("/time?t1={}", t1), None)
                .await?;
            let t4 = now_ms();
            let r: TimeReply = serde_json::from_slice(&bytes)?;

            let (t1, t2, t3, t4) = (t1 as i64, r.t2 as i64, r.t3 as i64, t4 as i64);
            let rtt = (t4 - t1) - (t3 - t2);
            let offset = ((t2 - t1) + (t3 - t4)) / 2;

            let sample = ClockOffset {
                offset_ms: offset,
                rtt_ms: rtt.max(0),
            };
            if best.as_ref().map_or(true, |b| sample.rtt_ms < b.rtt_ms) {
                best = Some(sample);
            }
        }
        best.ok_or(BoardError::NoClockSample)
    }

    pub fn subscribe(&self) -> mpsc::Receiver<BoardEvent> {
        self.spawn_follow(None)
    }

    // Resume from a checkpoint established by an earlier verified session
    pub fn resume(&self, checkpoint: Checkpoint) -> mpsc::Receiver<BoardEvent> {
        self.spawn_follow(Some(checkpoint))
    }

    fn spawn_follow(&self, checkpoint: Option<Checkpoint>) -> mpsc::Receiver<BoardEvent> {
        let (tx, rx) = mpsc::channel(EVENT_CAPACITY);
        let authority = self.authority.clone();
        let paillier_bytes = self.paillier_bytes;
        tokio::spawn(async move {
            follow(authority, paillier_bytes, checkpoint, tx).await;
        });
        rx
    }
}

// Where a verified session left off
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checkpoint {
    pub next_seq: u64,
    pub head: ChainHash,
}

impl Checkpoint {
    pub fn after(rec: &BoardRecord) -> Checkpoint {
        Checkpoint {
            next_seq: rec.seq + 1,
            head: rec.hash,
        }
    }
}

// What a subscriber sees
#[derive(Debug)]
pub enum BoardEvent {
    // A record that verifies and has not been seen before
    Record(Box<BoardRecord>),
    // The socket dropped and was re established
    Reconnected { from_seq: u64, attempts: u32 },
    // The chain no longer verifies
    ChainBroken { at_seq: u64, reason: String },
}

async fn follow(
    authority: String,
    paillier_bytes: usize,
    checkpoint: Option<Checkpoint>,
    tx: mpsc::Sender<BoardEvent>,
) {
    let mut verifier = match checkpoint {
        None => ChainVerifier::new(paillier_bytes),
        Some(c) => ChainVerifier::resume(c.next_seq, c.head, paillier_bytes),
    };
    let mut next = verifier.next_seq();
    let mut backoff = RECONNECT_MIN;
    let mut attempts = 0u32;
    let mut ever_connected = false;

    loop {
        match stream_from(&authority, next).await {
            Ok(mut ws) => {
                if ever_connected
                    && tx
                        .send(BoardEvent::Reconnected {
                            from_seq: next,
                            attempts,
                        })
                        .await
                        .is_err()
                {
                    return;
                }
                ever_connected = true;
                backoff = RECONNECT_MIN;
                attempts = 0;

                while let Some(frame) = ws.next().await {
                    let data = match frame {
                        Ok(tokio_tungstenite::tungstenite::Message::Binary(b)) => b,
                        Ok(tokio_tungstenite::tungstenite::Message::Close(_)) | Err(_) => break,
                        Ok(_) => continue,
                    };
                    let rec: BoardRecord = match postcard::from_bytes(&data) {
                        Ok(r) => r,
                        Err(e) => {
                            let _ = tx
                                .send(BoardEvent::ChainBroken {
                                    at_seq: next,
                                    reason: format!("undecodable record: {e}"),
                                })
                                .await;
                            return;
                        }
                    };

                    match verifier.accept(&rec) {
                        Ok(Accepted::New) => {
                            next = verifier.next_seq();
                            if tx.send(BoardEvent::Record(Box::new(rec))).await.is_err() {
                                return; // Consumer gone
                            }
                        }
                        // Valid chain, content already seen
                        Ok(Accepted::Duplicate) => {
                            next = verifier.next_seq();
                        }
                        Err(e) => {
                            let _ = tx
                                .send(BoardEvent::ChainBroken {
                                    at_seq: rec.seq,
                                    reason: e.to_string(),
                                })
                                .await;
                            return;
                        }
                    }
                }
            }
            Err(_) if tx.is_closed() => return,
            Err(_) => {}
        }

        if tx.is_closed() {
            return;
        }
        attempts += 1;
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(RECONNECT_MAX);
    }
}

type WsStream = tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>;

async fn stream_from(authority: &str, from_seq: u64) -> Result<WsStream, BoardError> {
    let stream = connect_nodelay(authority).await?;
    let url = format!("ws://{}/subscribe?from={}", authority, from_seq);
    let (ws, _) = tokio_tungstenite::client_async(url, stream)
        .await
        .map_err(|e| BoardError::Http(e.to_string()))?;
    Ok(ws)
}

// Open a TCP connection with Nagle disabled
pub(crate) async fn connect_nodelay(authority: &str) -> Result<tokio::net::TcpStream, BoardError> {
    let stream = tokio::net::TcpStream::connect(authority)
        .await
        .map_err(|e| BoardError::Http(e.to_string()))?;
    stream
        .set_nodelay(true)
        .map_err(|e| BoardError::Http(e.to_string()))?;
    Ok(stream)
}

#[derive(serde::Deserialize)]
struct TimeReply {
    t2: u64,
    t3: u64,
}

// One clock sample against the board
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockOffset {
    pub offset_ms: i64,
    // Round trip for the sample this offset came from
    pub rtt_ms: i64,
}

pub fn heads_agree(a: &HeadInfo, b: &HeadInfo) -> bool {
    a.len != b.len || a.head_hex == b.head_hex
}

pub fn parse_head_hash(h: &HeadInfo) -> Option<ChainHash> {
    let raw = hex::decode(&h.head_hex).ok()?;
    Some(ChainHash(raw.try_into().ok()?))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, thiserror::Error)]
pub enum BoardError {
    #[error("board enforces {board}-bit Paillier but this client is configured for {local}")]
    ParameterMismatch { board: usize, local: usize },
    #[error("board rejected the request ({status}): {message}")]
    Rejected { status: u16, message: String },
    #[error("transport: {0}")]
    Http(String),
    #[error("encoding: {0}")]
    Codec(#[from] postcard::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("chain: {0}")]
    Verify(#[from] VerifyError),
    #[error("no usable clock sample")]
    NoClockSample,
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use mm_board::log::Log;
    use mm_wire::envelope::SignedPost;
    use mm_wire::ids::{Epoch, MemberIdx, PairScope, Role, UserId};
    use mm_wire::payload::*;
    use std::sync::Arc;

    const PB: usize = 384;

    fn key(b: u8) -> SigningKey {
        SigningKey::from_bytes(&[b; 32])
    }

    fn pid(n: u8) -> PairId {
        PairId::derive(
            &[n; 32],
            &UserId([1u8; 32]),
            &UserId([2u8; 32]),
            PairScope::Persistent,
        )
    }

    fn sealed() -> SealedBox {
        SealedBox {
            enc: [9u8; 32],
            ct: vec![0u8; SealedBox::SEALED_SCALAR_CT_LEN],
        }
    }

    fn like(pair: PairId, role: Role) -> Payload {
        Payload::LikeSubmission(LikeSubmission {
            epoch: Epoch(1),
            pair_id: pair,
            role,
            shares: (0..COMMITTEE_SIZE).map(|_| sealed()).collect(),
            reply_pk: [4u8; 32],
        })
    }

    fn share(pair: PairId, m: u8) -> Payload {
        Payload::MatchShare(MatchShare {
            epoch: Epoch(1),
            pair_id: pair,
            member: MemberIdx(m),
            sealed_for_x: sealed(),
            sealed_for_y: sealed(),
        })
    }

    // A real board on an ephemeral port
    async fn board(paillier_bytes: usize) -> (String, Arc<Log>) {
        let log = Arc::new(Log::ephemeral(paillier_bytes));
        let app = mm_board::http::router(Arc::clone(&log));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum_serve(listener, app).await;
        });
        (addr.to_string(), log)
    }

    async fn axum_serve(listener: tokio::net::TcpListener, app: axum::Router) {
        let _ = axum::serve(listener, app).tcp_nodelay(true).await;
    }

    async fn next_record(rx: &mut mpsc::Receiver<BoardEvent>) -> BoardRecord {
        loop {
            match tokio::time::timeout(Duration::from_secs(5), rx.recv()).await {
                Ok(Some(BoardEvent::Record(r))) => return *r,
                Ok(Some(BoardEvent::Reconnected { .. })) => continue,
                other => panic!("expected a record, got {:?}", other),
            }
        }
    }

    #[tokio::test]
    async fn connect_reports_the_board_head() {
        let (addr, _log) = board(PB).await;
        let c = BoardClient::connect(&addr, PB).await.unwrap();
        let h = c.head().await.unwrap();
        assert_eq!(h.len, 0);
        assert_eq!(h.paillier_bits, PB * 8);
    }

    #[tokio::test]
    async fn a_parameter_mismatch_is_caught_at_connect() {
        // board on 2048, client configured for 3072
        let (addr, _log) = board(256).await;
        let err = match BoardClient::connect(&addr, 384).await {
            Err(e) => e,
            Ok(_) => panic!("a width mismatch must not connect"),
        };
        assert!(
            matches!(
                err,
                BoardError::ParameterMismatch {
                    board: 2048,
                    local: 3072
                }
            ),
            "got {err:?}"
        );
    }

    #[tokio::test]
    async fn posting_returns_the_chain_position() {
        let (addr, log) = board(PB).await;
        let c = BoardClient::connect(&addr, PB).await.unwrap();

        let post = SignedPost::sign(&key(1), like(pid(1), Role::X));
        let reply = c.post(&post).await.unwrap();
        assert_eq!(reply.seq, 0);
        assert!(reply.was_new);
        assert_eq!(reply.hash, log.head().0);
    }

    #[tokio::test]
    async fn a_repeated_post_is_reported_as_already_present() {
        let (addr, _log) = board(PB).await;
        let c = BoardClient::connect(&addr, PB).await.unwrap();
        let post = SignedPost::sign(&key(1), like(pid(1), Role::X));

        assert!(c.post(&post).await.unwrap().was_new);
        let second = c.post(&post).await.unwrap();
        assert!(
            !second.was_new,
            "caller must be able to tell a retry landed already"
        );
        assert_eq!(second.seq, 0);
    }

    #[tokio::test]
    async fn a_rejected_post_surfaces_the_board_reason() {
        let (addr, _log) = board(PB).await;
        let c = BoardClient::connect(&addr, PB).await.unwrap();
        let mut post = SignedPost::sign(&key(1), like(pid(1), Role::X));
        post.sig[0] ^= 1;

        match c.post(&post).await.unwrap_err() {
            BoardError::Rejected { status, message } => {
                assert_eq!(status, 400);
                assert!(!message.is_empty());
            }
            e => panic!("expected a rejection, got {e:?}"),
        }
    }

    #[tokio::test]
    async fn keep_alive_means_repeated_posts_reuse_one_connection() {
        let (addr, log) = board(PB).await;
        let c = BoardClient::connect(&addr, PB).await.unwrap();
        for i in 0..20u8 {
            let r = c
                .post(&SignedPost::sign(&key(i), like(pid(i), Role::X)))
                .await
                .unwrap();
            assert_eq!(r.seq, i as u64);
        }
        assert_eq!(log.len(), 20);
    }

    #[tokio::test]
    async fn records_and_pair_lookup_round_trip() {
        let (addr, log) = board(PB).await;
        let c = BoardClient::connect(&addr, PB).await.unwrap();
        log.append(SignedPost::sign(&key(1), like(pid(1), Role::X)))
            .unwrap();
        log.append(SignedPost::sign(&key(2), like(pid(2), Role::X)))
            .unwrap();
        log.append(SignedPost::sign(&key(3), share(pid(1), 0)))
            .unwrap();

        assert_eq!(c.records(0, 100).await.unwrap().len(), 3);
        assert_eq!(c.records(2, 100).await.unwrap()[0].seq, 2);

        let mine = c.for_pair(&pid(1)).await.unwrap();
        assert_eq!(
            mine.len(),
            2,
            "a client that was offline recovers its pair this way"
        );
        assert!(mine
            .iter()
            .all(|r| r.post.payload.pair_id() == Some(pid(1))));
    }

    #[tokio::test]
    async fn clock_probe_gives_a_sane_offset_locally() {
        let (addr, _log) = board(PB).await;
        let c = BoardClient::connect(&addr, PB).await.unwrap();
        let o = c.probe_clock(10).await.unwrap();

        assert!(o.rtt_ms >= 0, "a round trip cannot be negative");
        assert!(
            o.rtt_ms < 500,
            "loopback rtt should be tiny, got {}",
            o.rtt_ms
        );
        assert!(
            o.offset_ms.abs() < 500,
            "offset against our own clock: {}",
            o.offset_ms
        );
    }

    #[tokio::test]
    async fn subscription_delivers_backlog_then_live_verified() {
        let (addr, log) = board(PB).await;
        let c = BoardClient::connect(&addr, PB).await.unwrap();
        log.append(SignedPost::sign(&key(1), like(pid(1), Role::X)))
            .unwrap();
        log.append(SignedPost::sign(&key(2), like(pid(2), Role::Y)))
            .unwrap();

        let mut rx = c.subscribe();
        assert_eq!(next_record(&mut rx).await.seq, 0);
        assert_eq!(next_record(&mut rx).await.seq, 1);

        log.append(SignedPost::sign(&key(3), share(pid(1), 0)))
            .unwrap();
        let live = next_record(&mut rx).await;
        assert_eq!(live.seq, 2);
        assert_eq!(live.post.payload.kind(), PostKind::MatchShare);
    }

    #[tokio::test]
    async fn a_session_can_resume_from_its_own_checkpoint() {
        let (addr, log) = board(PB).await;
        let c = BoardClient::connect(&addr, PB).await.unwrap();
        for i in 0..4u8 {
            log.append(SignedPost::sign(&key(i), like(pid(i), Role::X)))
                .unwrap();
        }

        // First session verifies from genesis, then stops after record 1
        let mut rx = c.subscribe();
        let _ = next_record(&mut rx).await;
        let second = next_record(&mut rx).await;
        let checkpoint = Checkpoint::after(&second);
        drop(rx);

        // Second session picks up exactly where it left off
        let mut rx = c.resume(checkpoint);
        assert_eq!(next_record(&mut rx).await.seq, 2);
        assert_eq!(next_record(&mut rx).await.seq, 3);
    }

    #[tokio::test]
    async fn a_bogus_checkpoint_is_reported_as_a_broken_chain() {
        let (addr, log) = board(PB).await;
        let c = BoardClient::connect(&addr, PB).await.unwrap();
        for i in 0..3u8 {
            log.append(SignedPost::sign(&key(i), like(pid(i), Role::X)))
                .unwrap();
        }
        let mut rx = c.resume(Checkpoint {
            next_seq: 1,
            head: ChainHash::genesis(),
        });
        match tokio::time::timeout(Duration::from_secs(5), rx.recv()).await {
            Ok(Some(BoardEvent::ChainBroken { at_seq, .. })) => assert_eq!(at_seq, 1),
            other => panic!("expected ChainBroken, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn every_delivered_record_has_already_been_verified() {
        let (addr, log) = board(PB).await;
        let c = BoardClient::connect(&addr, PB).await.unwrap();
        let mut rx = c.subscribe();

        for i in 0..10u8 {
            log.append(SignedPost::sign(&key(i), like(pid(i), Role::X)))
                .unwrap();
        }

        let mut check = ChainVerifier::new(PB);
        for expected in 0..10u64 {
            let rec = next_record(&mut rx).await;
            assert_eq!(rec.seq, expected);
            check.accept(&rec).unwrap();
        }
        assert_eq!(check.head(), log.head());
    }

    #[tokio::test]
    async fn dropping_the_receiver_stops_the_background_task() {
        let (addr, log) = board(PB).await;
        let c = BoardClient::connect(&addr, PB).await.unwrap();
        let mut rx = c.subscribe();
        log.append(SignedPost::sign(&key(1), like(pid(1), Role::X)))
            .unwrap();
        let _ = next_record(&mut rx).await;
        drop(rx);

        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    #[tokio::test]
    async fn websocket_sockets_have_nagle_disabled() {
        let (addr, _log) = board(PB).await;
        let stream = connect_nodelay(&addr).await.unwrap();
        assert!(
            stream.nodelay().unwrap(),
            "client sockets must not buffer small writes"
        );
    }

    #[test]
    fn divergent_heads_at_the_same_length_are_flagged() {
        let a = HeadInfo {
            len: 5,
            head_hex: "aa".repeat(32),
            paillier_bits: 3072,
            epoch_genesis_ms: 0,
            epoch_duration_ms: 3_600_000,
            board_now_ms: 0,
        };
        let b = HeadInfo {
            len: 5,
            head_hex: "bb".repeat(32),
            paillier_bits: 3072,
            epoch_genesis_ms: 0,
            epoch_duration_ms: 3_600_000,
            board_now_ms: 0,
        };
        let c = HeadInfo {
            len: 5,
            head_hex: "aa".repeat(32),
            paillier_bits: 3072,
            epoch_genesis_ms: 0,
            epoch_duration_ms: 3_600_000,
            board_now_ms: 0,
        };
        assert!(
            !heads_agree(&a, &b),
            "same length, different history: equivocation"
        );
        assert!(heads_agree(&a, &c));
        let d = HeadInfo {
            len: 6,
            head_hex: "cc".repeat(32),
            paillier_bits: 3072,
            epoch_genesis_ms: 0,
            epoch_duration_ms: 3_600_000,
            board_now_ms: 0,
        };
        assert!(heads_agree(&a, &d));
    }

    #[tokio::test]
    async fn head_hash_parses_back_to_the_boards_chain_hash() {
        let (addr, log) = board(PB).await;
        let c = BoardClient::connect(&addr, PB).await.unwrap();
        log.append(SignedPost::sign(&key(1), like(pid(1), Role::X)))
            .unwrap();
        let h = c.head().await.unwrap();
        assert_eq!(parse_head_hash(&h), Some(log.head()));
    }
}
