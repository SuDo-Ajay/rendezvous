use mm_wire::envelope::{BoardRecord, ChainHash, PostId, SignedPost, VerifyError};
use mm_wire::ids::PairId;
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::RwLock;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::broadcast;

// How many records a slow subscriber may fall behind before it is dropped and has to re sync
const BROADCAST_CAPACITY: usize = 4096;

// Outcome of an append
#[derive(Clone, Debug)]
pub enum Appended {
    // New content
    New(BoardRecord),
    // This content was already at record.seq
    AlreadyPresent(BoardRecord),
}

impl Appended {
    pub fn record(&self) -> &BoardRecord {
        match self {
            Appended::New(r) | Appended::AlreadyPresent(r) => r,
        }
    }
    pub fn is_new(&self) -> bool {
        matches!(self, Appended::New(_))
    }
}

struct Inner {
    records: Vec<BoardRecord>,
    by_post_id: HashMap<PostId, u64>,
    // Which records belong to which pair
    by_pair: HashMap<PairId, Vec<u64>>,
    head: ChainHash,
    last_ms: u64,
    file: Option<BufWriter<File>>,
}

pub struct Log {
    inner: RwLock<Inner>,
    tx: broadcast::Sender<BoardRecord>,
    paillier_bytes: usize,
}

impl Log {
    pub fn open(path: Option<&Path>, paillier_bytes: usize) -> Result<Log, LogError> {
        let (tx, _) = broadcast::channel(BROADCAST_CAPACITY);
        let mut inner = Inner {
            records: Vec::new(),
            by_post_id: HashMap::new(),
            by_pair: HashMap::new(),
            head: ChainHash::genesis(),
            last_ms: 0,
            file: None,
        };

        if let Some(p) = path {
            let mut f = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .open(p)?;
            let mut buf = Vec::new();
            f.read_to_end(&mut buf)?;
            let good_bytes = replay(&mut inner, &buf, paillier_bytes)?;
            // A crash mid write leaves a partial trailing record, drop it rather than refusing to start
            if good_bytes < buf.len() {
                f.set_len(good_bytes as u64)?;
            }
            f.seek(SeekFrom::End(0))?;
            inner.file = Some(BufWriter::new(f));
        }

        Ok(Log {
            inner: RwLock::new(inner),
            tx,
            paillier_bytes,
        })
    }

    pub fn ephemeral(paillier_bytes: usize) -> Log {
        Log::open(None, paillier_bytes).expect("ephemeral log cannot fail")
    }

    // Append a post, timestamping it with the board's clock
    pub fn append(&self, post: SignedPost) -> Result<Appended, LogError> {
        self.append_at(post, now_ms())
    }

    // Append with an explicit timestamp
    pub fn append_at(&self, post: SignedPost, now: u64) -> Result<Appended, LogError> {
        post.verify()?;
        post.payload.well_formed(self.paillier_bytes)?;

        let id = post.id();
        let mut inner = self.inner.write().expect("log lock poisoned");

        if let Some(&seq) = inner.by_post_id.get(&id) {
            return Ok(Appended::AlreadyPresent(
                inner.records[seq as usize].clone(),
            ));
        }

        let seq = inner.records.len() as u64;
        let ts = now.max(inner.last_ms);
        let rec = BoardRecord::append(&inner.head, seq, ts, post);

        if let Some(f) = inner.file.as_mut() {
            let bytes = postcard::to_allocvec(&rec)?;
            f.write_all(&(bytes.len() as u32).to_le_bytes())?;
            f.write_all(&bytes)?;
            f.flush()?;
        }

        inner.head = rec.hash;
        inner.last_ms = ts;
        inner.by_post_id.insert(id, seq);
        if let Some(pair) = rec.post.payload.pair_id() {
            inner.by_pair.entry(pair).or_default().push(seq);
        }
        inner.records.push(rec.clone());
        drop(inner);

        // Fails only when nobody is subscribed, which is not an error
        let _ = self.tx.send(rec.clone());
        Ok(Appended::New(rec))
    }

    pub fn len(&self) -> u64 {
        self.inner.read().expect("log lock poisoned").records.len() as u64
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn paillier_bytes(&self) -> usize {
        self.paillier_bytes
    }

    pub fn head(&self) -> ChainHash {
        self.inner.read().expect("log lock poisoned").head
    }

    pub fn range(&self, from_seq: u64, limit: usize) -> Vec<BoardRecord> {
        let inner = self.inner.read().expect("log lock poisoned");
        let start = (from_seq as usize).min(inner.records.len());
        let end = (start + limit).min(inner.records.len());
        inner.records[start..end].to_vec()
    }

    pub fn for_pair(&self, pair: &PairId) -> Vec<BoardRecord> {
        let inner = self.inner.read().expect("log lock poisoned");
        inner
            .by_pair
            .get(pair)
            .map(|seqs| {
                seqs.iter()
                    .map(|s| inner.records[*s as usize].clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    // Catch up and subscribe atomically
    pub fn subscribe_from(
        &self,
        from_seq: u64,
    ) -> (Vec<BoardRecord>, broadcast::Receiver<BoardRecord>) {
        let inner = self.inner.read().expect("log lock poisoned");
        let rx = self.tx.subscribe();
        let start = (from_seq as usize).min(inner.records.len());
        let backlog = inner.records[start..].to_vec();
        (backlog, rx)
    }
}

fn replay(inner: &mut Inner, buf: &[u8], paillier_bytes: usize) -> Result<usize, LogError> {
    let mut off = 0usize;
    while off + 4 <= buf.len() {
        let len = u32::from_le_bytes(buf[off..off + 4].try_into().unwrap()) as usize;
        let body = off + 4;
        if body + len > buf.len() {
            break;
        }
        let rec: BoardRecord = postcard::from_bytes(&buf[body..body + len])?;

        let seq = inner.records.len() as u64;
        if rec.seq != seq {
            return Err(LogError::Corrupt(format!(
                "replay: expected seq {}, file has {}",
                seq, rec.seq
            )));
        }
        if rec.prev_hash != inner.head || rec.recomputed_hash() != rec.hash {
            return Err(LogError::Corrupt(format!(
                "replay: chain broken at seq {}",
                seq
            )));
        }
        rec.post.verify()?;
        rec.post.payload.well_formed(paillier_bytes)?;

        inner.head = rec.hash;
        inner.last_ms = rec.posted_at_ms;
        inner.by_post_id.insert(rec.post.id(), seq);
        if let Some(pair) = rec.post.payload.pair_id() {
            inner.by_pair.entry(pair).or_default().push(seq);
        }
        inner.records.push(rec);
        off = body + len;
    }
    Ok(off)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, thiserror::Error)]
pub enum LogError {
    #[error("post rejected: {0}")]
    Rejected(#[from] VerifyError),
    #[error("malformed post: {0}")]
    Malformed(#[from] mm_wire::payload::MalformedPost),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("encoding: {0}")]
    Codec(#[from] postcard::Error),
    #[error("log corrupt: {0}")]
    Corrupt(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use mm_wire::envelope::{Accepted, ChainVerifier};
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

    fn verify_whole_log(log: &Log) {
        let mut v = ChainVerifier::new(PB);
        for r in log.range(0, usize::MAX) {
            assert_eq!(v.accept(&r).unwrap(), Accepted::New);
        }

        assert_eq!(v.head(), log.head());
        assert_eq!(v.next_seq(), log.len());
    }

    #[test]
    fn appends_form_a_valid_chain() {
        let log = Log::ephemeral(PB);
        assert!(log.is_empty());
        assert_eq!(log.head(), ChainHash::genesis());

        for i in 0..5u8 {
            let a = log
                .append(SignedPost::sign(&key(i), like(pid(i), Role::X)))
                .unwrap();
            assert!(a.is_new());
            assert_eq!(a.record().seq, i as u64);
        }

        assert_eq!(log.len(), 5);
        verify_whole_log(&log);
    }

    #[test]
    fn retrying_a_post_is_idempotent() {
        let log = Log::ephemeral(PB);
        let post = SignedPost::sign(&key(1), like(pid(1), Role::X));

        let first = log.append(post.clone()).unwrap();
        assert!(first.is_new());
        let second = log.append(post).unwrap();

        assert!(!second.is_new(), "a retry must not add a record");
        assert_eq!(first.record().seq, second.record().seq);
        assert_eq!(log.len(), 1);
    }

    #[test]
    fn bad_signature_is_rejected() {
        let log = Log::ephemeral(PB);
        let mut post = SignedPost::sign(&key(1), like(pid(1), Role::X));
        post.sig[0] ^= 1;
        assert!(matches!(log.append(post), Err(LogError::Rejected(_))));
        assert!(log.is_empty());
    }

    #[test]
    fn malformed_payload_is_rejected() {
        let log = Log::ephemeral(PB);
        let bad = Payload::TripleRoundB(TripleRoundB {
            epoch: Epoch(1),
            pair_id: pid(1),
            from: MemberIdx(1),
            to: MemberIdx(1),
            cross: PaillierCt(vec![0u8; 2 * PB]),
        });

        assert!(matches!(
            log.append(SignedPost::sign(&key(1), bad)),
            Err(LogError::Malformed(_))
        ));
        assert!(log.is_empty());
    }

    #[test]
    fn timestamps_never_go_backwards() {
        let log = Log::ephemeral(PB);
        log.append_at(SignedPost::sign(&key(1), like(pid(1), Role::X)), 1_000)
            .unwrap();
        let r = log
            .append_at(SignedPost::sign(&key(2), like(pid(2), Role::X)), 500)
            .unwrap();

        assert_eq!(r.record().posted_at_ms, 1_000);
        verify_whole_log(&log);
    }

    #[test]
    fn pair_index_finds_only_that_pair() {
        let log = Log::ephemeral(PB);
        log.append(SignedPost::sign(&key(1), like(pid(1), Role::X)))
            .unwrap();
        log.append(SignedPost::sign(&key(2), like(pid(2), Role::X)))
            .unwrap();
        log.append(SignedPost::sign(&key(3), share(pid(1), 0)))
            .unwrap();

        let found = log.for_pair(&pid(1));

        assert_eq!(found.len(), 2);
        assert!(found
            .iter()
            .all(|r| r.post.payload.pair_id() == Some(pid(1))));
        assert!(log.for_pair(&pid(9)).is_empty());
    }

    #[test]
    fn range_clamps_instead_of_panicking() {
        let log = Log::ephemeral(PB);
        log.append(SignedPost::sign(&key(1), like(pid(1), Role::X)))
            .unwrap();

        assert_eq!(log.range(0, 100).len(), 1);
        assert_eq!(log.range(5, 100).len(), 0);
        assert_eq!(log.range(0, 0).len(), 0);
    }

    #[test]
    fn concurrent_appends_produce_one_valid_chain() {
        let log = Arc::new(Log::ephemeral(PB));
        let mut handles = Vec::new();
        for t in 0..8u8 {
            let log = Arc::clone(&log);
            handles.push(std::thread::spawn(move || {
                for i in 0..10u8 {
                    let p = SignedPost::sign(&key(t), like(pid(t * 10 + i), Role::X));
                    log.append(p).unwrap();
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }

        assert_eq!(log.len(), 80);
        verify_whole_log(&log);
    }

    #[test]
    fn concurrent_retries_of_the_same_post_collapse_to_one() {
        let log = Arc::new(Log::ephemeral(PB));
        let post = SignedPost::sign(&key(1), like(pid(1), Role::X));
        let mut handles = Vec::new();
        for _ in 0..8 {
            let log = Arc::clone(&log);
            let post = post.clone();
            handles.push(std::thread::spawn(move || {
                log.append(post).unwrap().is_new()
            }));
        }

        let news: usize = handles
            .into_iter()
            .map(|h| h.join().unwrap() as usize)
            .sum();

        assert_eq!(news, 1, "exactly one append should be new");
        assert_eq!(log.len(), 1);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn subscriber_sees_backlog_then_live() {
        let log = Log::ephemeral(PB);
        log.append(SignedPost::sign(&key(1), like(pid(1), Role::X)))
            .unwrap();
        log.append(SignedPost::sign(&key(2), like(pid(2), Role::X)))
            .unwrap();

        let (backlog, mut rx) = log.subscribe_from(0);
        assert_eq!(backlog.len(), 2);

        log.append(SignedPost::sign(&key(3), like(pid(3), Role::X)))
            .unwrap();
        let live = rx.recv().await.unwrap();

        assert_eq!(live.seq, 2);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn subscribe_from_a_later_point_skips_the_backlog() {
        let log = Log::ephemeral(PB);
        for i in 0..3u8 {
            log.append(SignedPost::sign(&key(i), like(pid(i), Role::X)))
                .unwrap();
        }
        let (backlog, _rx) = log.subscribe_from(2);

        assert_eq!(backlog.len(), 1);
        assert_eq!(backlog[0].seq, 2);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn no_record_falls_between_backlog_and_stream() {
        let log = Arc::new(Log::ephemeral(PB));
        for i in 0..5u8 {
            log.append(SignedPost::sign(&key(i), like(pid(i), Role::X)))
                .unwrap();
        }

        let (backlog, mut rx) = log.subscribe_from(0);
        let writer = {
            let log = Arc::clone(&log);
            std::thread::spawn(move || {
                for i in 5..15u8 {
                    log.append(SignedPost::sign(&key(i), like(pid(i), Role::X)))
                        .unwrap();
                }
            })
        };

        let mut seen: Vec<u64> = backlog.iter().map(|r| r.seq).collect();
        while seen.len() < 15 {
            seen.push(rx.recv().await.unwrap().seq);
        }
        writer.join().unwrap();

        seen.sort_unstable();
        seen.dedup();

        assert_eq!(seen, (0..15).collect::<Vec<u64>>());
    }

    #[test]
    fn reopening_continues_the_same_chain() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("board.log");

        let head_before = {
            let log = Log::open(Some(&path), PB).unwrap();
            for i in 0..4u8 {
                log.append(SignedPost::sign(&key(i), like(pid(i), Role::X)))
                    .unwrap();
            }
            log.head()
        };

        let log = Log::open(Some(&path), PB).unwrap();
        assert_eq!(log.len(), 4);
        assert_eq!(log.head(), head_before, "restart must not fork the history");
        verify_whole_log(&log);

        let r = log
            .append(SignedPost::sign(&key(9), like(pid(9), Role::X)))
            .unwrap();

        assert_eq!(r.record().seq, 4);
        verify_whole_log(&log);
    }

    #[test]
    fn dedup_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("board.log");
        let post = SignedPost::sign(&key(1), like(pid(1), Role::X));
        {
            let log = Log::open(Some(&path), PB).unwrap();
            log.append(post.clone()).unwrap();
        }
        let log = Log::open(Some(&path), PB).unwrap();

        assert!(!log.append(post).unwrap().is_new());
        assert_eq!(log.len(), 1);
    }

    #[test]
    fn a_partial_trailing_record_is_discarded_not_fatal() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("board.log");
        {
            let log = Log::open(Some(&path), PB).unwrap();
            for i in 0..3u8 {
                log.append(SignedPost::sign(&key(i), like(pid(i), Role::X)))
                    .unwrap();
            }
        }
        {
            let mut f = OpenOptions::new().append(true).open(&path).unwrap();
            f.write_all(&999u32.to_le_bytes()).unwrap();
            f.write_all(&[0u8; 40]).unwrap();
        }
        let log = Log::open(Some(&path), PB).unwrap();

        assert_eq!(log.len(), 3);
        verify_whole_log(&log);
        assert_eq!(Log::open(Some(&path), PB).unwrap().len(), 3);
    }

    #[test]
    fn a_tampered_file_refuses_to_open() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("board.log");
        {
            let log = Log::open(Some(&path), PB).unwrap();
            for i in 0..3u8 {
                log.append(SignedPost::sign(&key(i), like(pid(i), Role::X)))
                    .unwrap();
            }
        }
        {
            let mut buf = Vec::new();
            File::open(&path).unwrap().read_to_end(&mut buf).unwrap();
            let mid = buf.len() / 2;
            buf[mid] ^= 0xFF;
            File::create(&path).unwrap().write_all(&buf).unwrap();
        }

        assert!(
            Log::open(Some(&path), PB).is_err(),
            "must refuse rather than serve a second, incompatible history"
        );
    }
}
