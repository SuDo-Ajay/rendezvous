// HTTP and WebSocket surface for the board.

use crate::limits::{Limiter, Refusal};
use crate::log::{Appended, Log, LogError};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
pub use mm_wire::api::{AppendReply, HeadInfo};

use mm_wire::envelope::SignedPost;
use mm_wire::ids::PairId;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::broadcast::error::RecvError;

// Largest post that is accepted
const MAX_BODY: usize = 1280 * 1024;

// Records per catch-up page
const MAX_PAGE: usize = 4096;

// Close code telling a subscriber it fell too far behind and must GET again
const CLOSE_LAGGED: u16 = 4000;

// One hour, starting at the Unix epoch
pub fn default_schedule() -> mm_wire::sortition::EpochSchedule {
    mm_wire::sortition::EpochSchedule {
        genesis_ms: 0,
        duration_ms: 3_600_000,
    }
}

// Cross-origin isolation headers.
pub fn router_with_app(log: Arc<Log>, app_dir: Option<&std::path::Path>) -> Router {
    router_with_app_and_limits(
        BoardState {
            log,
            limiter: Arc::new(Limiter::new(crate::limits::Limits::default())),
            schedule: default_schedule(),
            trust_forwarded_for: false,
        },
        app_dir,
    )
}

pub fn router_with_app_and_limits(state: BoardState, app_dir: Option<&std::path::Path>) -> Router {
    let mut r = router_with_limits(state);
    if let Some(dir) = app_dir {
        r = r.fallback_service(
            tower_http::services::ServeDir::new(dir).append_index_html_on_directories(true),
        );
    }
    r.layer(tower_http::set_header::SetResponseHeaderLayer::overriding(
        axum::http::HeaderName::from_static("cross-origin-opener-policy"),
        axum::http::HeaderValue::from_static("same-origin"),
    ))
    .layer(tower_http::set_header::SetResponseHeaderLayer::overriding(
        axum::http::HeaderName::from_static("cross-origin-embedder-policy"),
        axum::http::HeaderValue::from_static("require-corp"),
    ))
    .layer(tower_http::set_header::SetResponseHeaderLayer::overriding(
        axum::http::HeaderName::from_static("cross-origin-resource-policy"),
        axum::http::HeaderValue::from_static("cross-origin"),
    ))
}

// Everything a handler needs
#[derive(Clone)]
pub struct BoardState {
    pub log: Arc<Log>,
    pub limiter: Arc<Limiter>,
    // The epoch calendar this board runs on
    pub schedule: mm_wire::sortition::EpochSchedule,
    // Take the client address from X-Forwarded-For rather than the socket
    pub trust_forwarded_for: bool,
}

// The address to charge this request to
fn client_ip(
    state: &BoardState,
    headers: &axum::http::HeaderMap,
    peer: Option<SocketAddr>,
) -> IpAddr {
    if state.trust_forwarded_for {
        if let Some(v) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
            // Left-most entry is the original client; the rest are proxies.
            if let Some(first) = v.split(',').next() {
                if let Ok(ip) = first.trim().parse::<IpAddr>() {
                    return ip;
                }
            }
        }
    }
    peer.map(|a| a.ip()).unwrap_or(IpAddr::from([0, 0, 0, 0]))
}

pub fn router(log: Arc<Log>) -> Router {
    router_with_limits(BoardState {
        log,
        limiter: Arc::new(Limiter::new(crate::limits::Limits::default())),
        schedule: default_schedule(),
        trust_forwarded_for: false,
    })
}

pub fn router_with_limits(state: BoardState) -> Router {
    Router::new()
        .route("/append", post(post_append))
        .route("/records", get(get_records))
        .route("/pair/:pair_id", get(get_pair))
        .route("/head", get(get_head))
        .route("/time", get(get_time))
        .route("/subscribe", get(ws_subscribe))
        .layer(axum::extract::DefaultBodyLimit::max(MAX_BODY))
        // The browser client will be served from a different origin than the board
        .layer(tower_http::cors::CorsLayer::permissive())
        .with_state(state)
}

async fn post_append(
    State(state): State<BoardState>,
    headers: axum::http::HeaderMap,
    peer: Option<axum::extract::ConnectInfo<SocketAddr>>,
    body: axum::body::Bytes,
) -> Result<Response, ApiError> {
    // Charged before the signature is checked
    let ip = client_ip(&state, &headers, peer.map(|c| c.0));
    state
        .limiter
        .check_append(ip, state.log.len(), body.len())
        .map_err(ApiError::Refused)?;

    let post: SignedPost = postcard::from_bytes(&body).map_err(|_| ApiError::BadEncoding)?;
    let appended = state.log.append(post)?;
    let rec = appended.record();
    let reply = AppendReply {
        seq: rec.seq,
        hash: rec.hash.0,
        posted_at_ms: rec.posted_at_ms,
        was_new: matches!(appended, Appended::New(_)),
    };
    Ok(octet_stream(
        postcard::to_allocvec(&reply).map_err(|_| ApiError::Internal)?,
    ))
}

#[derive(Deserialize)]
struct RangeQuery {
    #[serde(default)]
    from: u64,
    limit: Option<usize>,
}

async fn get_records(
    State(state): State<BoardState>,
    Query(q): Query<RangeQuery>,
) -> Result<Response, ApiError> {
    let limit = q.limit.unwrap_or(MAX_PAGE).min(MAX_PAGE);
    let recs = state.log.range(q.from, limit);
    Ok(octet_stream(
        postcard::to_allocvec(&recs).map_err(|_| ApiError::Internal)?,
    ))
}

// Every post for one pair in board order
async fn get_pair(
    State(state): State<BoardState>,
    Path(pair_hex): Path<String>,
) -> Result<Response, ApiError> {
    let raw = hex::decode(&pair_hex).map_err(|_| ApiError::BadPairId)?;
    let bytes: [u8; 32] = raw.try_into().map_err(|_| ApiError::BadPairId)?;
    let recs = state.log.for_pair(&PairId(bytes));
    Ok(octet_stream(
        postcard::to_allocvec(&recs).map_err(|_| ApiError::Internal)?,
    ))
}

async fn get_head(State(state): State<BoardState>) -> Json<HeadInfo> {
    Json(HeadInfo {
        len: state.log.len(),
        head_hex: hex::encode(state.log.head().0),
        paillier_bits: state.log.paillier_bytes() * 8,
        epoch_genesis_ms: state.schedule.genesis_ms,
        epoch_duration_ms: state.schedule.duration_ms,
        board_now_ms: now_ms(),
    })
}

#[derive(Deserialize)]
struct TimeQuery {
    // Client's send timestamp
    t1: Option<u64>,
}

// Four-timestamp exchange, as NTP does it
#[derive(Serialize, Deserialize)]
pub struct TimeReply {
    pub t1: Option<u64>,
    pub t2: u64,
    pub t3: u64,
}

async fn get_time(Query(q): Query<TimeQuery>) -> Json<TimeReply> {
    let t2 = now_ms();
    let t3 = now_ms();
    Json(TimeReply { t1: q.t1, t2, t3 })
}

#[derive(Deserialize)]
struct SubscribeQuery {
    #[serde(default)]
    from: u64,
}

async fn ws_subscribe(
    State(state): State<BoardState>,
    Query(q): Query<SubscribeQuery>,
    ws: WebSocketUpgrade,
) -> Response {
    ws.on_upgrade(move |socket| subscription(socket, state, q.from))
}

async fn subscription(mut socket: WebSocket, state: BoardState, from: u64) {
    let Some(_slot) = state.limiter.subscribe() else {
        let _ = socket
            .send(Message::Close(Some(axum::extract::ws::CloseFrame {
                code: 4001,
                reason: "board is at its subscriber limit".into(),
            })))
            .await;
        return;
    };
    let log = state.log;
    // Backlog and live stream are taken together under one read lock so no record can land in the gap between them
    let (backlog, mut rx) = log.subscribe_from(from);

    for rec in backlog {
        let Ok(bytes) = postcard::to_allocvec(&rec) else {
            return;
        };
        if socket.send(Message::Binary(bytes)).await.is_err() {
            return;
        }
    }

    loop {
        match rx.recv().await {
            Ok(rec) => {
                let Ok(bytes) = postcard::to_allocvec(&rec) else {
                    return;
                };
                if socket.send(Message::Binary(bytes)).await.is_err() {
                    return;
                }
            }
            // The subscriber was too slow and records were dropped from the channel
            Err(RecvError::Lagged(_)) => {
                let _ = socket
                    .send(Message::Close(Some(axum::extract::ws::CloseFrame {
                        code: CLOSE_LAGGED,
                        reason: "lagged; resubscribe from your last seq".into(),
                    })))
                    .await;
                return;
            }
            Err(RecvError::Closed) => return,
        }
    }
}

fn octet_stream(bytes: Vec<u8>) -> Response {
    (
        StatusCode::OK,
        [(axum::http::header::CONTENT_TYPE, "application/octet-stream")],
        bytes,
    )
        .into_response()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("body is not a valid postcard-encoded post")]
    BadEncoding,
    #[error("refused: {0:?}")]
    Refused(Refusal),
    #[error("pair id must be 32 hex-encoded bytes")]
    BadPairId,
    #[error("{0}")]
    Log(#[from] LogError),
    #[error("internal error")]
    Internal,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        // A rejected post is the client's fault and it should know why
        if let ApiError::Refused(r) = &self {
            return match r {
                Refusal::TooFast { retry_after_secs } => (
                    StatusCode::TOO_MANY_REQUESTS,
                    [(
                        axum::http::header::RETRY_AFTER,
                        retry_after_secs.to_string(),
                    )],
                    format!("posting too fast; retry in {retry_after_secs}s"),
                )
                    .into_response(),
                Refusal::BoardFull { max_records } => (
                    StatusCode::INSUFFICIENT_STORAGE,
                    format!("board is full at {max_records} records; retrying will not help"),
                )
                    .into_response(),
            };
        }
        let status = match &self {
            ApiError::BadEncoding | ApiError::BadPairId => StatusCode::BAD_REQUEST,
            ApiError::Log(LogError::Rejected(_)) | ApiError::Log(LogError::Malformed(_)) => {
                StatusCode::BAD_REQUEST
            }
            ApiError::Log(_) | ApiError::Internal => StatusCode::INTERNAL_SERVER_ERROR,
            ApiError::Refused(_) => unreachable!("handled above"),
        };
        (status, self.to_string()).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use ed25519_dalek::SigningKey;
    use futures_util::StreamExt;
    use http_body_util::BodyExt;
    use mm_wire::envelope::BoardRecord;
    use mm_wire::ids::{Epoch, MemberIdx, PairScope, Role, UserId};
    use mm_wire::payload::*;
    use tower::ServiceExt;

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

    fn app() -> (Router, Arc<Log>) {
        let log = Arc::new(Log::ephemeral(PB));
        (router(Arc::clone(&log)), log)
    }

    async fn body_bytes(r: Response) -> Vec<u8> {
        r.into_body().collect().await.unwrap().to_bytes().to_vec()
    }

    fn append_req(post: &SignedPost) -> Request<Body> {
        Request::builder()
            .method("POST")
            .uri("/append")
            .body(Body::from(postcard::to_allocvec(post).unwrap()))
            .unwrap()
    }

    #[tokio::test]
    async fn append_returns_the_chain_position() {
        let (app, log) = app();
        let post = SignedPost::sign(&key(1), like(pid(1), Role::X));
        let res = app.oneshot(append_req(&post)).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let reply: AppendReply = postcard::from_bytes(&body_bytes(res).await).unwrap();
        assert_eq!(reply.seq, 0);
        assert!(reply.was_new);
        assert_eq!(
            reply.hash,
            log.head().0,
            "client must be able to confirm placement"
        );
    }

    #[tokio::test]
    async fn a_retried_append_is_flagged_not_duplicated() {
        let (app, log) = app();
        let post = SignedPost::sign(&key(1), like(pid(1), Role::X));

        let first = app.clone().oneshot(append_req(&post)).await.unwrap();
        let first: AppendReply = postcard::from_bytes(&body_bytes(first).await).unwrap();
        let second = app.oneshot(append_req(&post)).await.unwrap();
        let second: AppendReply = postcard::from_bytes(&body_bytes(second).await).unwrap();

        assert!(first.was_new);
        assert!(
            !second.was_new,
            "a timeout retry must not restart the client's timer"
        );
        assert_eq!(first.seq, second.seq);
        assert_eq!(log.len(), 1);
    }

    #[tokio::test]
    async fn a_bad_signature_is_a_client_error() {
        let (app, log) = app();
        let mut post = SignedPost::sign(&key(1), like(pid(1), Role::X));
        post.sig[0] ^= 1;
        let res = app.oneshot(append_req(&post)).await.unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
        assert!(log.is_empty());
    }

    #[tokio::test]
    async fn garbage_body_is_a_client_error_not_a_panic() {
        let (app, _) = app();
        let res = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/append")
                    .body(Body::from(vec![0xFFu8; 64]))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn oversized_body_is_refused() {
        let (app, _) = app();
        let res = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/append")
                    .body(Body::from(vec![0u8; MAX_BODY + 1]))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_ne!(res.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn records_paginate_and_clamp() {
        let (app, log) = app();
        for i in 0..5u8 {
            log.append(SignedPost::sign(&key(i), like(pid(i), Role::X)))
                .unwrap();
        }

        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/records?from=2&limit=2")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let recs: Vec<BoardRecord> = postcard::from_bytes(&body_bytes(res).await).unwrap();
        assert_eq!(recs.len(), 2);
        assert_eq!(recs[0].seq, 2);

        let res = app
            .oneshot(
                Request::builder()
                    .uri("/records?from=99")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let recs: Vec<BoardRecord> = postcard::from_bytes(&body_bytes(res).await).unwrap();
        assert!(recs.is_empty());
    }

    #[tokio::test]
    async fn pair_route_filters_to_one_pair() {
        let (app, log) = app();
        log.append(SignedPost::sign(&key(1), like(pid(1), Role::X)))
            .unwrap();
        log.append(SignedPost::sign(&key(2), like(pid(2), Role::X)))
            .unwrap();
        log.append(SignedPost::sign(&key(3), share(pid(1), 0)))
            .unwrap();

        let uri = format!("/pair/{}", hex::encode(pid(1).0));
        let res = app
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let recs: Vec<BoardRecord> = postcard::from_bytes(&body_bytes(res).await).unwrap();
        assert_eq!(recs.len(), 2);
        assert!(recs
            .iter()
            .all(|r| r.post.payload.pair_id() == Some(pid(1))));
    }

    #[tokio::test]
    async fn a_malformed_pair_id_is_a_client_error() {
        let (app, _) = app();
        let res = app
            .oneshot(
                Request::builder()
                    .uri("/pair/nothex")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn head_matches_the_log() {
        let (app, log) = app();
        log.append(SignedPost::sign(&key(1), like(pid(1), Role::X)))
            .unwrap();

        let res = app
            .oneshot(Request::builder().uri("/head").body(Body::empty()).unwrap())
            .await
            .unwrap();
        let info: HeadInfo = serde_json::from_slice(&body_bytes(res).await).unwrap();
        assert_eq!(info.len, 1);
        assert_eq!(info.head_hex, hex::encode(log.head().0));
        assert_eq!(
            info.paillier_bits,
            PB * 8,
            "clients need this to detect a config mismatch"
        );
    }

    #[tokio::test]
    async fn time_returns_a_usable_four_timestamp_sample() {
        let (app, _) = app();
        let t1 = now_ms();
        let res = app
            .oneshot(
                Request::builder()
                    .uri(format!("/time?t1={}", t1))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let r: TimeReply = serde_json::from_slice(&body_bytes(res).await).unwrap();
        let t4 = now_ms();

        assert_eq!(
            r.t1,
            Some(t1),
            "t1 must be echoed so the sample is self-contained"
        );
        assert!(r.t3 >= r.t2, "board timestamps must be ordered");
        assert!(r.t3 - r.t2 <= 5);
        let rtt = (t4 - t1) as i64 - (r.t3 - r.t2) as i64;
        assert!(rtt >= 0, "rtt must not come out negative");
    }

    #[tokio::test]
    async fn time_works_without_t1() {
        let (app, _) = app();
        let res = app
            .oneshot(Request::builder().uri("/time").body(Body::empty()).unwrap())
            .await
            .unwrap();
        let r: TimeReply = serde_json::from_slice(&body_bytes(res).await).unwrap();
        assert_eq!(r.t1, None);
    }

    // Bind a real socket
    async fn serve() -> (String, Arc<Log>) {
        let log = Arc::new(Log::ephemeral(PB));
        let app = router(Arc::clone(&log));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        (format!("ws://{}", addr), log)
    }

    #[tokio::test]
    async fn subscriber_receives_backlog_then_live_records() {
        let (base, log) = serve().await;
        log.append(SignedPost::sign(&key(1), like(pid(1), Role::X)))
            .unwrap();
        log.append(SignedPost::sign(&key(2), like(pid(2), Role::X)))
            .unwrap();

        let (mut ws, _) = tokio_tungstenite::connect_async(format!("{}/subscribe?from=0", base))
            .await
            .unwrap();

        let mut seqs = Vec::new();
        for _ in 0..2 {
            let msg = ws.next().await.unwrap().unwrap();
            let rec: BoardRecord = postcard::from_bytes(&msg.into_data()).unwrap();
            seqs.push(rec.seq);
        }
        assert_eq!(seqs, vec![0, 1]);

        // Appended after the subscription is live
        log.append(SignedPost::sign(&key(3), like(pid(3), Role::X)))
            .unwrap();
        let msg = ws.next().await.unwrap().unwrap();
        let rec: BoardRecord = postcard::from_bytes(&msg.into_data()).unwrap();
        assert_eq!(rec.seq, 2);

        ws.close(None).await.unwrap();
    }

    #[tokio::test]
    async fn subscriber_can_resume_from_a_sequence_number() {
        let (base, log) = serve().await;
        for i in 0..4u8 {
            log.append(SignedPost::sign(&key(i), like(pid(i), Role::X)))
                .unwrap();
        }

        let (mut ws, _) = tokio_tungstenite::connect_async(format!("{}/subscribe?from=3", base))
            .await
            .unwrap();
        let msg = ws.next().await.unwrap().unwrap();
        let rec: BoardRecord = postcard::from_bytes(&msg.into_data()).unwrap();
        assert_eq!(rec.seq, 3, "must not replay what the client already has");
        ws.close(None).await.unwrap();
    }

    #[tokio::test]
    async fn records_stream_in_chain_order() {
        let (base, log) = serve().await;
        let (mut ws, _) = tokio_tungstenite::connect_async(format!("{}/subscribe?from=0", base))
            .await
            .unwrap();

        for i in 0..8u8 {
            log.append(SignedPost::sign(&key(i), like(pid(i), Role::X)))
                .unwrap();
        }

        // The client feeds these straight into ChainVerifier so order and linkage must survive the transport
        let mut v = mm_wire::envelope::ChainVerifier::new(PB);
        for _ in 0..8 {
            let msg = ws.next().await.unwrap().unwrap();
            let rec: BoardRecord = postcard::from_bytes(&msg.into_data()).unwrap();
            v.accept(&rec).unwrap();
        }
        assert_eq!(v.head(), log.head());
        ws.close(None).await.unwrap();
    }

    #[tokio::test]
    async fn a_post_made_over_http_reaches_a_live_subscriber() {
        let (base, _log) = serve().await;
        let http = base.replacen("ws://", "http://", 1);

        let (mut ws, _) = tokio_tungstenite::connect_async(format!("{}/subscribe?from=0", base))
            .await
            .unwrap();

        let post = SignedPost::sign(&key(7), like(pid(7), Role::Y));
        let body = postcard::to_allocvec(&post).unwrap();
        let res = reqwest_free_post(&http, "/append", body).await;
        let reply: AppendReply = postcard::from_bytes(&res).unwrap();
        assert!(reply.was_new);

        let msg = ws.next().await.unwrap().unwrap();
        let rec: BoardRecord = postcard::from_bytes(&msg.into_data()).unwrap();
        assert_eq!(rec.seq, reply.seq);
        assert_eq!(rec.post, post);
        ws.close(None).await.unwrap();
    }

    async fn reqwest_free_post(base: &str, path: &str, body: Vec<u8>) -> Vec<u8> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let addr = base.trim_start_matches("http://");
        let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
        let head = format!(
            "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            path,
            addr,
            body.len()
        );
        s.write_all(head.as_bytes()).await.unwrap();
        s.write_all(&body).await.unwrap();
        let mut raw = Vec::new();
        s.read_to_end(&mut raw).await.unwrap();
        let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        raw[split + 4..].to_vec()
    }
}
