// The client binary

use anyhow::{bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use mm_client::board_client::{BoardClient, BoardEvent};
use mm_client::identity::{CommitteeIdentity, Identity, Keystore, Peer};
use mm_client::member::MemberEngine;
use mm_client::user::{Outcome, UserEngine, UserError};
use mm_wire::envelope::{BoardRecord, SignedPost};
use mm_wire::ids::{Epoch, MemberIdx, PairScope, UserId};
use mm_wire::payload::Payload;
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::mpsc::Receiver;

#[derive(Parser)]
#[command(
    name = "mm-client",
    about = "Matchmaking committee member and user client"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    // Create a keystore
    Keygen(KeygenArgs),
    // Serve as a committee member until told to stop
    Member(MemberArgs),
    // Submit one like or ignore and wait for the answer
    User(UserArgs),
}

#[derive(Args)]
struct KeygenArgs {
    #[arg(long)]
    keystore: PathBuf,
    // Also generate committee keys, including the slow Paillier keypair
    #[arg(long)]
    committee: bool,
    #[arg(long, default_value_t = 0)]
    index: u8,
    #[arg(long, default_value_t = 1)]
    epoch: u64,
    #[arg(long, default_value_t = 3072)]
    paillier_bits: usize,
}

#[derive(Args, Clone)]
struct MemberArgs {
    #[arg(long)]
    board: String,
    #[arg(long)]
    keystore: PathBuf,
    #[arg(long, default_value_t = 3072)]
    paillier_bits: usize,
    // Randomisers precomputed per key this member encrypts under
    #[arg(long, default_value_t = 64)]
    pool_size: usize,
}

#[derive(Args, Clone)]
struct UserArgs {
    #[arg(long)]
    board: String,
    #[arg(long)]
    keystore: PathBuf,
    // Peer's UserId, hex
    #[arg(long)]
    peer: String,
    #[arg(long, conflicts_with = "ignore")]
    like: bool,
    #[arg(long)]
    ignore: bool,
    // Wait until the peer's submission is on the board before submitting
    #[arg(long)]
    after_peer: bool,
    #[arg(long, default_value_t = 1)]
    epoch: u64,
    #[arg(long, default_value_t = 3072)]
    paillier_bits: usize,
    // Give up rather than hang if the committee never answers
    #[arg(long, default_value_t = 120)]
    timeout_secs: u64,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();

    match cli.cmd {
        Cmd::Keygen(a) => keygen(a),
        Cmd::Member(a) => {
            let shutdown = async {
                let _ = tokio::signal::ctrl_c().await;
            };
            run_member(a, shutdown).await
        }
        Cmd::User(a) => {
            let out = run_user(a).await?;
            println!("{}", serde_json::to_string(&out)?);
            if matches!(out.outcome.as_str(), "inconsistent") {
                bail!("shares did not reconstruct to a bit; this run is not valid");
            }
            Ok(())
        }
    }
}

fn keygen(a: KeygenArgs) -> Result<()> {
    if a.keystore.exists() {
        bail!(
            "{} already exists; refusing to overwrite (a lost committee key strands \
             every ciphertext already addressed to it)",
            a.keystore.display()
        );
    }
    let mut rng = rand::rngs::OsRng;
    let identity = Identity::generate(&mut rng);
    let committee = a.committee.then(|| {
        CommitteeIdentity::generate(
            &identity,
            Epoch(a.epoch),
            MemberIdx(a.index),
            a.paillier_bits,
            &mut rng,
        )
    });

    let user_id = identity.user_id();
    let ks = Keystore {
        identity,
        committee,
    };
    ks.save(&a.keystore).context("writing keystore")?;

    println!(
        "{}",
        serde_json::json!({
            "kind": "keygen",
            "user_id": hex::encode(user_id.0),
            "keystore": a.keystore.display().to_string(),
            "committee": a.committee,
            "paillier_bits": a.committee.then_some(a.paillier_bits),
        })
    );
    Ok(())
}

async fn run_member(
    a: MemberArgs,
    shutdown: impl std::future::Future<Output = ()> + Send,
) -> Result<()> {
    let paillier_bytes = a.paillier_bits / 8;
    let ks = Keystore::load(&a.keystore).context("loading keystore")?;
    let committee = ks
        .committee
        .context("this keystore has no committee keys; regenerate it with --committee")?;

    let signing = committee.signing_key().clone();
    let idx = committee.member;
    let epoch = committee.epoch;
    let board = BoardClient::connect(&a.board, paillier_bytes).await?;

    let mut rng = rand::rngs::OsRng;
    let mut engine = MemberEngine::new(committee, paillier_bytes, a.pool_size, &mut rng);

    let mut rx = board.subscribe();
    board
        .post(&SignedPost::sign(&signing, engine.announcement()))
        .await?;

    println!(
        "{}",
        serde_json::json!({
            "kind": "member_ready",
            "member": idx.0,
            "epoch": epoch.0,
            "paillier_bits": a.paillier_bits,
            "board": a.board,
        })
    );

    tokio::pin!(shutdown);

    let mut announced_ready = false;
    loop {
        tokio::select! {
            _ = &mut shutdown => break,
            ev = rx.recv() => match ev {
                Some(BoardEvent::Record(rec)) => {
                    for payload in engine.on_record(&rec, &mut rng) {
                        board.post(&SignedPost::sign(&signing, payload)).await?;
                    }
                    if !announced_ready && engine.roster_complete() {
                        announced_ready = true;
                        println!(
                            "{}",
                            serde_json::json!({
                                "kind": "roster_ready",
                                "member": idx.0,
                                "epoch": epoch.0,
                                "de_owner": engine.is_de_owner(),
                            })
                        );
                    }
                }
                Some(BoardEvent::Reconnected { from_seq, attempts }) => {
                    println!(
                        "{}",
                        serde_json::json!({
                            "kind": "member_reconnect",
                            "member": idx.0,
                            "at_ms": std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_millis() as u64)
                                .unwrap_or(0),
                            "from_seq": from_seq,
                            "attempts": attempts,
                        })
                    );
                    tracing::warn!(from_seq, attempts, "subscription reconnected");
                }
                Some(BoardEvent::ChainBroken { at_seq, reason }) => {
                    bail!("board chain broke at seq {at_seq}: {reason}");
                }
                None => break,
            }
        }
    }
    tracing::info!(member = idx.0, "member stopped");
    Ok(())
}

#[derive(serde::Serialize)]
pub struct UserRun {
    pub kind: &'static str,
    pub user_id: String,
    pub peer_id: String,
    pub pair_id: String,
    pub submitted_like: bool,
    pub outcome: String,
    pub latency: Option<mm_client::user::PairLatency>,
}

async fn run_user(a: UserArgs) -> Result<UserRun> {
    let paillier_bytes = a.paillier_bits / 8;
    let like = a.like || !a.ignore;
    let peer_raw = hex::decode(&a.peer).context("--peer must be hex")?;
    let peer_id = UserId(
        peer_raw
            .clone()
            .try_into()
            .map_err(|_| anyhow::anyhow!("--peer must be 32 bytes"))?,
    );

    let ks = Keystore::load(&a.keystore).context("loading keystore")?;
    let me = ks.identity.user_id();
    let board = BoardClient::connect(&a.board, paillier_bytes).await?;

    let mut engine = UserEngine::new(ks.identity, Epoch(a.epoch), PairScope::Persistent);
    let mut rx = board.subscribe();
    board.post(&engine.registration()).await?;

    let deadline = tokio::time::Instant::now() + Duration::from_secs(a.timeout_secs);
    let mut peer: Option<Peer> = None;
    let mut rng = rand::rngs::OsRng;

    // Phase 1 - Wait until we know the committee and the peer's dh key
    while peer.is_none() || !engine.roster_complete() {
        let rec = next_record(&mut rx, &mut engine, deadline).await?;
        if peer.is_none() {
            peer = peer_from(&rec, &peer_id);
        }
    }
    let peer = peer.expect("checked");
    let pair_id = engine.pair_id_for(&peer);

    // Phase 2 - Optionally hold until the other side has posted, so this client is unambiguously the second submitter
    if a.after_peer {
        while !engine.peer_submitted(&pair_id) {
            let _ = next_record(&mut rx, &mut engine, deadline).await?;
        }
    }

    // Phase 3 - submit. The clock starts inside submit
    let (pair_id, post) = match engine.submit(&peer, like, &mut rng) {
        Ok(v) => v,
        Err(UserError::AlreadySubmitted) => bail!("already submitted for this pair"),
        Err(e) => bail!(e),
    };
    board.post(&post).await?;

    // Phase 4 - Wait for three sealed shares
    while engine.outcome(&pair_id).is_none() {
        let _ = next_record(&mut rx, &mut engine, deadline).await?;
    }

    let outcome = engine.outcome(&pair_id).expect("checked");
    Ok(UserRun {
        kind: "user_run",
        user_id: hex::encode(me.0),
        peer_id: hex::encode(peer_id.0),
        pair_id: hex::encode(pair_id.0),
        submitted_like: like,
        outcome: match outcome {
            Outcome::Match => "match".into(),
            Outcome::NoMatch => "no_match".into(),
            Outcome::Inconsistent(v) => {
                tracing::error!(value = v, "shares did not reconstruct to a bit");
                "inconsistent".to_string()
            }
        },
        latency: engine.latency(&pair_id).cloned(),
    })
}

async fn next_record(
    rx: &mut Receiver<BoardEvent>,
    engine: &mut UserEngine,
    deadline: tokio::time::Instant,
) -> Result<BoardRecord> {
    loop {
        match tokio::time::timeout_at(deadline, rx.recv()).await {
            Err(_) => bail!("timed out waiting for the board"),
            Ok(None) => bail!("board subscription closed"),
            Ok(Some(BoardEvent::Record(rec))) => {
                engine.on_record(&rec);
                return Ok(*rec);
            }
            Ok(Some(BoardEvent::Reconnected { from_seq, attempts })) => {
                tracing::warn!(from_seq, attempts, "subscription reconnected mid-run");
                engine.note_reconnect();
            }
            Ok(Some(BoardEvent::ChainBroken { at_seq, reason })) => {
                bail!("board chain broke at seq {at_seq}: {reason}")
            }
        }
    }
}

fn peer_from(rec: &BoardRecord, want: &UserId) -> Option<Peer> {
    let Payload::Register(reg) = &rec.post.payload else {
        return None;
    };
    let p = Peer::from_registration(&rec.post.author, reg).ok()?;
    (p.user_id == *want).then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mm_board::log::Log;
    use std::sync::Arc;

    const BITS: usize = 1024;

    async fn board() -> String {
        let log = Arc::new(Log::ephemeral(BITS / 8));
        let app = mm_board::http::router(log);
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap().to_string();
        tokio::spawn(async move {
            let _ = axum::serve(l, app).tcp_nodelay(true).await;
        });
        addr
    }

    fn keystore(dir: &std::path::Path, name: &str, committee: Option<u8>) -> (PathBuf, UserId) {
        let path = dir.join(name);
        let mut rng = rand::rngs::OsRng;
        let identity = Identity::generate(&mut rng);
        let user_id = identity.user_id();
        let c = committee.map(|i| {
            CommitteeIdentity::generate(&identity, Epoch(1), MemberIdx(i), BITS, &mut rng)
        });
        Keystore {
            identity,
            committee: c,
        }
        .save(&path)
        .unwrap();
        (path, user_id)
    }

    // Board, three members and two users over real HTTP and WebSocket
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_mutual_like_matches_over_the_real_transport() {
        let addr = board().await;
        let dir = tempfile::tempdir().unwrap();

        let mut stops = Vec::new();
        for i in 0..3u8 {
            let (ks, _) = keystore(dir.path(), &format!("c{i}.json"), Some(i));
            let args = MemberArgs {
                board: addr.clone(),
                keystore: ks,
                paillier_bits: BITS,
                pool_size: 8,
            };
            let (tx, rx) = tokio::sync::oneshot::channel::<()>();
            stops.push(tx);
            tokio::spawn(async move {
                let _ = run_member(args, async {
                    let _ = rx.await;
                })
                .await;
            });
        }

        let (alice_ks, alice_id) = keystore(dir.path(), "alice.json", None);
        let (bob_ks, bob_id) = keystore(dir.path(), "bob.json", None);

        let user = |ks: PathBuf, peer: UserId, after: bool| UserArgs {
            board: addr.clone(),
            keystore: ks,
            peer: hex::encode(peer.0),
            like: true,
            ignore: false,
            after_peer: after,
            epoch: 1,
            paillier_bits: BITS,
            timeout_secs: 60,
        };

        // Bob holds until Alice has posted, making him the second submitter
        let bob = tokio::spawn(run_user(user(bob_ks, alice_id, true)));
        let alice = run_user(user(alice_ks, bob_id, false)).await.unwrap();
        let bob = bob.await.unwrap().unwrap();

        assert_eq!(alice.outcome, "match");
        assert_eq!(bob.outcome, "match");
        assert_eq!(
            alice.pair_id, bob.pair_id,
            "both sides must use the same rendezvous"
        );

        let bl = bob.latency.unwrap();
        assert!(
            bl.was_second,
            "the --after-peer client must be the second submitter"
        );
        assert_eq!(bl.shares_seen, 3);
        assert_eq!(bl.reconnects, 0, "a clean run has no reconnects");
        assert!(bl.completed_us.unwrap() > 0);
        assert!(!alice.latency.unwrap().was_second);

        for s in stops {
            let _ = s.send(());
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn an_unreciprocated_like_does_not_match() {
        let addr = board().await;
        let dir = tempfile::tempdir().unwrap();
        let mut stops = Vec::new();
        for i in 0..3u8 {
            let (ks, _) = keystore(dir.path(), &format!("c{i}.json"), Some(i));
            let args = MemberArgs {
                board: addr.clone(),
                keystore: ks,
                paillier_bits: BITS,
                pool_size: 8,
            };
            let (tx, rx) = tokio::sync::oneshot::channel::<()>();
            stops.push(tx);
            tokio::spawn(async move {
                let _ = run_member(args, async {
                    let _ = rx.await;
                })
                .await;
            });
        }

        let (alice_ks, alice_id) = keystore(dir.path(), "alice.json", None);
        let (bob_ks, bob_id) = keystore(dir.path(), "bob.json", None);
        let mk = |ks: PathBuf, peer: UserId, like: bool, after: bool| UserArgs {
            board: addr.clone(),
            keystore: ks,
            peer: hex::encode(peer.0),
            like,
            ignore: !like,
            after_peer: after,
            epoch: 1,
            paillier_bits: BITS,
            timeout_secs: 60,
        };

        let bob = tokio::spawn(run_user(mk(bob_ks, alice_id, false, true)));
        let alice = run_user(mk(alice_ks, bob_id, true, false)).await.unwrap();
        let bob = bob.await.unwrap().unwrap();

        assert_eq!(alice.outcome, "no_match");
        assert_eq!(bob.outcome, "no_match");
        for s in stops {
            let _ = s.send(());
        }
    }

    #[test]
    fn keygen_refuses_to_clobber_an_existing_keystore() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("k.json");
        let a = || KeygenArgs {
            keystore: path.clone(),
            committee: false,
            index: 0,
            epoch: 1,
            paillier_bits: 1024,
        };
        keygen(a()).unwrap();
        assert!(
            keygen(a()).is_err(),
            "overwriting a committee key would strand ciphertexts already sent to it"
        );
    }

    #[tokio::test]
    async fn a_parameter_mismatch_fails_before_anything_is_posted() {
        let addr = board().await;
        let dir = tempfile::tempdir().unwrap();
        let (ks, _) = keystore(dir.path(), "c0.json", Some(0));
        let args = MemberArgs {
            board: addr,
            keystore: ks,
            paillier_bits: 3072,
            pool_size: 4,
        };
        let err = run_member(args, std::future::pending::<()>())
            .await
            .unwrap_err();
        assert!(err.to_string().contains("Paillier"), "got: {err}");
    }
}
