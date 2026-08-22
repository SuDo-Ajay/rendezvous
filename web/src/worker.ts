/**
 * The worker. Owns the wasm engine, the WebSocket, and every POST.
 *
 * All of it lives off the main thread because none of it is cheap: committee
 * key generation runs for tens of seconds, Paillier decryption for tens of
 * milliseconds, and both would freeze the tab. The transport comes along for
 * the ride so that a record can go from socket to engine without a hop through
 * the main thread, which would otherwise sit inside the measured window.
 *
 * The main thread sends commands and receives events. It never sees a board
 * record before the engine has verified it, and it has no way to hand the
 * engine anything unverified -- `onRecord` in the wasm is the only door, and
 * only this file calls it.
 */

import init, {
  WasmDevice,
  promptCatalogue as promptCatalogueJson,
  validatePhrase,
  wordCandidates,
  wordlistSize,
} from '../pkg/mm_wasm.js';
import type { KeygenReply, KeygenRequest } from './keygen.worker';

// ---------------------------------------------------------------- protocol

export type Command =
  | { type: 'init'; boardUrl: string; config: BoardConfig; paillierBits: number; keystoreJson?: string }
  // Restore is not login: a different phrase is a different person, not a
  // failed attempt.
  | { type: 'restore'; boardUrl: string; config: BoardConfig; paillierBits: number; phrase: string }
  | { type: 'revealPhrase' }
  // The whole profile in one piece, in the same shape the directory reports it
  // in, so a card renders our own profile and somebody else's from one set of
  // helpers. The engine takes JSON and validates it as a whole; translating to
  // its spelling is this file's job, not the interface's.
  | { type: 'postProfile'; profile: MyProfile }
  | { type: 'submit'; peerUserId: string; like: boolean }
  // The bytes of one record, for the inspector. Answered from what this device
  // already holds; the board is not asked again.
  | { type: 'recordBytes'; seq: number }
  | { type: 'refresh' };
// There is no command here that begins committee duty, and there must never be
// one. Privacy holds while one member of three is honest; a device that could
// seat itself would simply seat itself for the pair it wanted to read, and the
// guarantee would be worth nothing. The only way to serve is to be drawn.

/** The board's calendar, from `/head`. Every client draws against the same one. */
export interface BoardConfig {
  epochGenesisMs: number;
  epochDurationMs: number;
  /** Below this many entrants no committee forms. Defaults to twice the size. */
  minEntrants?: number;
}

/** The draw, as the interface needs to show it. */
export interface SortitionStatus {
  epoch: number;
  entrants: number;
  min_entrants: number;
  committee_size: number;
  committee_formed: boolean;
  /**
   * Entrants excluded from this epoch's draw for registering after its anchor.
   *
   * Non-zero with `committee_formed: false` is a different fact from a short
   * headcount: there are enough people, they were simply all present too late
   * to enter a draw whose seed they could already see. A committee forms at the
   * next boundary. It is what a fresh board looks like for its first full
   * epoch, and it is not an error.
   */
  entrants_too_late: number;
  /**
   * Whether this device has a ticket in the draw *now open* -- which is the
   * draw for `next_epoch`, not for `epoch`.
   *
   * The epoch now running was drawn an epoch ago and cannot be joined. That is
   * the point of drawing ahead: a committee that could still change while it
   * was serving would split the board between devices that sealed to the old
   * one and devices that sealed to the new, with neither set of pairs able to
   * complete and nothing anywhere looking wrong.
   */
  entered: boolean;
  seat: number | null;
  /** The epoch tickets are being posted for: the one after `epoch`. */
  next_epoch: number;
  /** Entrants so far in the draw now open. */
  next_entrants: number;
  /** Whether the next epoch's committee is already decided. */
  next_committee_formed: boolean;
  /**
   * This device's seat next epoch, if it has been drawn one.
   *
   * Known before the epoch begins, which is the whole reason the draw runs
   * ahead: the key share can be derived during the current epoch instead of
   * during the first minute of the term it is needed for.
   *
   * Speculative until the epoch turns. The draw for `next_epoch` is still open,
   * so a later entrant with a lower ticket can still displace this device --
   * which is fine, and is why a derived key share is cached against the seat it
   * was derived for rather than against the epoch alone.
   */
  next_seat: number | null;
  /**
   * False means there is no committee to seal a decision to. On a small board
   * that is the ordinary state, not a fault -- and it means like and pass
   * cannot be offered at all, rather than offered and then failing.
   */
  decisions_available: boolean;
  epoch_ends_ms: number;
}

export type Event =
  | { type: 'ready'; userId: string; keystoreJson: string }
  // Sent only in response to an explicit request. Never logged, never included
  // in an error, never rendered on the board or event views.
  | { type: 'phrase'; words: string[] }
  | { type: 'record'; record: RecordView }
  | { type: 'chain'; status: ChainStatus }
  | { type: 'directory'; entries: DirectoryEntry[] }
  // Our own published profile, which `directory()` deliberately leaves out.
  | { type: 'profile'; profile: MyProfile | null }
  /**
   * A profile post the board already held, so it appended nothing.
   *
   * Only reachable by editing back to a version exactly as published before:
   * posts are addressed by the hash of their content, so re-posting one is a
   * no-op and the newest version stays whatever it was. Nothing is broken, but
   * the edit did not happen and the interface has to be able to say so.
   */
  | { type: 'profileUnchanged' }
  | { type: 'onboarding'; state: Onboarding }
  | { type: 'committee'; status: CommitteeStatus | null }
  | { type: 'sortition'; status: SortitionStatus }
  | { type: 'timing'; pairId: string; timing: Timing | null }
  /**
   * One record exactly as it arrived. `null` when it has aged out of the cache.
   *
   * Hex rather than bytes because it crosses `postMessage` into a view that
   * only ever renders it, and because whoever reads this next should be in no
   * doubt that nothing on the other side is going to parse it.
   */
  | { type: 'recordBytes'; seq: number; hex: string | null }
  /**
   * Decisions that outlived their committee have been sent to the new one.
   *
   * Announced after the fact, never asked about. The person decided when they
   * tapped; a committee standing down is the system's business, not a reason to
   * put a settled choice back in front of them. Only decisions actually re-sent
   * are counted -- see `resubmitStale`.
   */
  | { type: 'resubmitted'; count: number }
  | { type: 'log'; level: 'info' | 'warn' | 'error'; text: string }
  | { type: 'error'; text: string };

export interface RecordView {
  seq: number;
  posted_at_ms: number;
  kind: string;
  author_hex: string;
  pair_id_hex: string | null;
  bytes: number;
  hash_hex: string;
  fresh: boolean;
}

export interface ChainStatus { length: number; head_hex: string; verified: boolean }

/** The epoch calendar, read from the board so every client draws against the
 *  same boundaries. Times are board timestamps, not this device's clock. */
export interface EpochSchedule {
  epoch_genesis_ms: number;
  epoch_duration_ms: number;
}

/** Onboarding facts, so the flow can be resumed rather than remembered. */
export interface Onboarding {
  /** The board already holds a profile authored by this device. Survives a
   *  restore onto a device with no local state, which a marker does not. */
  hasPublishedProfile: boolean;
  /**
   * How many profile posts this device has authored, over the whole log.
   *
   * Counted rather than remembered, because the number is the point: an edit
   * appends, and every earlier version is still there. A local tally would
   * reset on a restore and quietly under-report what the board holds.
   */
  profileVersions: number;
}

/** One answered prompt on the wire: an id from the catalogue, and the answer.
 *  The question text is not carried -- it is looked up, so a client cannot
 *  publish a question that does not exist. */
export interface Prompt {
  id: number;
  answer: string;
}

/** A prompt as a reader sees it, with the question resolved from the catalogue. */
export interface PromptView extends Prompt {
  question: string;
  category: string;
}

/** One entry in the fixed set of questions a profile may answer. */
export interface PromptDef {
  id: number;
  category: string;
  text: string;
}

export interface DirectoryEntry {
  user_id: string;
  display_name: string;
  bio: string;
  age: number | null;
  /**
   * Gallery, in display order. Ready-to-use `data:image/webp;base64,…` strings.
   *
   * The image itself, carried in the post. There is no avatar field and no url
   * anywhere: the first photo is the avatar, and a url would mean a fetch that
   * told its host which address looked at which person. Hand one straight to an
   * `<img src>`; converting it on the way would cost a megabyte to arrive back
   * where it started.
   */
  photos: string[];
  prompts: PromptView[];
  reachable: boolean;
  pair_id: string | null;
  state: 'undecided' | 'submitted' | 'matched' | 'no_match' | 'error';
}

/**
 * This device's own published profile, as `myProfile()` reports it.
 *
 * Separate from `DirectoryEntry` because the directory is everybody *else* --
 * the engine leaves us out of it on purpose, since a person is not someone to
 * discover or decide about. Spelled the way the engine spells it on the way in
 * and on the way out, so nothing in between has to translate.
 */
export interface MyProfile {
  displayName: string;
  bio: string;
  /**
   * Required, 18-120, and derived rather than entered.
   *
   * The date it comes from is one of some thirty thousand values and never
   * leaves the device; this is one of eighty. On a log that keeps everything
   * forever that is the difference between an attribute and an identifier.
   */
  age: number;
  /**
   * Data URLs on the way out and base64 on the way in, and the engine accepts
   * either -- a `data:` prefix is stripped there rather than here, so what came
   * back from `myProfile()` can be handed straight back to `profilePost()`.
   */
  photos: string[];
  prompts: PromptView[];
}

export interface Timing {
  protocol_us: number | null;
  total_us: number | null;
  prepare_us: number;
  /** Null until both decisions are on the board. Separates human wait from
   *  protocol work; do not infer it from elapsed time. */
  second_submission_us: number | null;
  first_share_us: number | null;
  straggler_us: number | null;
  shares_seen: number;
  reconnects: number;
}

/** Present only while serving. `null` is the ordinary case. */
export interface CommitteeStatus {
  member_index: number;
  epoch: number;
  roster_size: number;
  roster_ready: boolean;
  /** False between selection and the key share being installed -- a real
   *  window of tens of seconds, not a formality. */
  keys_ready: boolean;
  is_de_owner: boolean;
  pairs_served: number;
  pairs_completed: number;
  pairs: PairProgress[];
}

export interface PairProgress {
  pair_id_hex: string;
  /** 0 awaiting submissions, 1 round A, 2 round B, 3 done. */
  stage: 0 | 1 | 2 | 3;
}

// ------------------------------------------------------------------ state

let boardUrl = '';
let device: WasmDevice | null = null;
let socket: WebSocket | null = null;
let reconnectDelay = 250;
let stopped = false;
let paillierBits = 0;
let pollTimer: number | null = null;
/** One pass of the draw loop at a time; it posts, and posting twice enters twice. */
let loopBusy = false;
/** A pass arrived while one was running, and must not be lost. See `sortitionLoop`. */
let loopAgain = false;
/**
 * The epoch this device has actually taken up a seat in, once the keys are in.
 *
 * Not `device.isServing()`, which turns true at `assignDuty` -- before any key
 * exists, and with no way back. An attempt that gets that far and then fails,
 * on a refused cache entry or a seat that moved, would leave the engine
 * reporting duty forever and every later attempt blocked by its own first one.
 * This says what actually happened, so a failure is retried on the next pass.
 */
let servedEpoch: number | null = null;
/** Whether the last frame found this device serving, so the end of a term is sent. */
let wasServing = false;
/**
 * Key searches in flight, by what they are for.
 *
 * A set rather than a scalar, because two can now overlap. A device serving
 * epoch E may be drawn for E+1 as well, and the search for E+1 runs during E --
 * that is the entire point of drawing an epoch ahead. A single "the epoch whose
 * search is running" would let the second start over and over, one per record,
 * each spawning a worker that burns a core for a minute.
 *
 * Preparing and serving are separate namespaces on purpose. `derivePrimes`
 * resolves only when its child worker answers, and a child killed under memory
 * pressure answers never -- so a hung preparation would otherwise still be
 * "in flight" at the boundary and would block the serve of the very epoch it
 * was preparing for. Kept apart, the worst a hung search costs is one wasted
 * core; the boundary falls back to searching again, which is what happened
 * before any of this existed.
 */
const keygenInFlight = new Set<string>();
const prepKey = (epoch: number, seat: number) => `prepare:${epoch}:${seat}`;
const serveKey = (epoch: number, seat: number) => `serve:${epoch}:${seat}`;
/**
 * A seat as a person counts it, for log lines only.
 *
 * Seats are 0-based and must stay that way: the index selects a roster entry,
 * seeds the key share, and goes on the wire. But these lines are rendered in
 * the app's event view, and "committee member 0" reads as a fault to anybody
 * who has not written an array subscript. Every other use of `seat` is raw.
 */
const seatLabel = (seat: number) => seat + 1;
/**
 * The epoch this device has already posted a ticket for.
 *
 * The engine only knows an entry exists once its record comes back off the
 * board, and several records can arrive in that window -- each one running this
 * loop again. Without this the device enters the same draw a dozen times. The
 * draw itself is keyed by user and would ignore the extras; the board would
 * still carry them.
 *
 * This is the epoch the ticket is *for*, which is the one after the one
 * running. Keying it on the current epoch instead would enter the same draw
 * twice at every boundary and never enter the one after.
 */
let ticketedEpoch: number | null = null;
/**
 * The longest the board has said its log is.
 *
 * Whether this device has already entered an epoch's draw is only knowable once
 * its own ticket has been read back, so entering before the replay has caught up
 * enters twice -- once on every reload, for the life of the epoch.
 */
let boardLenSeen = 0;
/**
 * Whether the board's clock has been read at least once.
 *
 * Until it has, this device does not know which epoch it is in -- and acting on
 * the draw without knowing that means entering the wrong one and looking up the
 * wrong epoch's key share. The socket starts replaying immediately, so this is
 * not a theoretical window: it is every startup.
 */
let headSeen = false;
/** The board's clock as of the last `/head`, held until it is safe to apply. */
let lastBoardNowMs = 0;
let headFetched = false;

/** How many profile posts we have authored. See `Onboarding.profileVersions`. */
let profileVersions = 0;

/**
 * Every record as it arrived on the wire, by sequence.
 *
 * Kept so the inspector can show a record's actual bytes. Re-fetching from the
 * board would be the obvious alternative and is the wrong one twice over: this
 * screen works with no network, and the frame is already in hand -- asking for
 * it again would also mean trusting a second answer about a record this device
 * has already verified.
 *
 * Capped at the same depth the main thread keeps rows for, so the two run out
 * together and the inspector is never offered for a row it cannot fill -- and
 * capped again by bytes, because a profile post is now a megabyte and a count
 * on its own stopped bounding anything.
 */
const frames = new Map<number, Uint8Array>();
const FRAME_CAP = 500;
/**
 * Total bytes of retained frames.
 *
 * Eight megabytes: five hundred protocol records is under a megabyte, so this
 * changes nothing for them, while a run of full profiles gives up the oldest
 * rather than the device giving up its memory.
 */
const FRAME_BYTE_CAP = 8 * 1024 * 1024;
/**
 * Our own signing key, as the board spells it in `author_hex`.
 *
 * `user_id` is a hash of it, so the two cannot be compared directly. What can
 * be compared is the moment `hasPublishedProfile` turns true: the record that
 * flipped it is ours, and its author is us from then on.
 */
let myAuthorHex: string | null = null;

/** Ciphertext pool the member engine pre-builds. Matches the old client default. */
const POOL_SIZE = 64;

const emit = (e: Event) => (self as unknown as Worker).postMessage(e);
const log = (text: string, level: 'info' | 'warn' | 'error' = 'info') =>
  emit({ type: 'log', level, text });

// ---------------------------------------------------------------- storage
//
// The same database the keystore lives in, so a reset takes all of it. Two
// things are kept: which way each decision went, and the committee key share
// for an epoch.

const DB = 'matchmaking';
const STORE = 'keystore';

function idb(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB, 1);
    req.onupgradeneeded = () => {
      if (!req.result.objectStoreNames.contains(STORE)) req.result.createObjectStore(STORE);
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

async function idbGet(key: string): Promise<string | null> {
  try {
    const db = await idb();
    return await new Promise((resolve, reject) => {
      const tx = db.transaction(STORE, 'readonly');
      const req = tx.objectStore(STORE).get(key);
      req.onsuccess = () => resolve((req.result as string) ?? null);
      req.onerror = () => reject(req.error);
    });
  } catch {
    return null;
  }
}

async function idbPut(key: string, value: string): Promise<void> {
  try {
    const db = await idb();
    await new Promise<void>((resolve, reject) => {
      const tx = db.transaction(STORE, 'readwrite');
      tx.objectStore(STORE).put(value, key);
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error);
    });
  } catch {
    /* nothing persists this session; the work still happens */
  }
}

async function idbKeys(): Promise<string[]> {
  try {
    const db = await idb();
    return await new Promise((resolve, reject) => {
      const tx = db.transaction(STORE, 'readonly');
      const req = tx.objectStore(STORE).getAllKeys();
      req.onsuccess = () => resolve(req.result.map(String));
      req.onerror = () => reject(req.error);
    });
  } catch {
    return [];
  }
}

async function idbDelete(key: string): Promise<void> {
  try {
    const db = await idb();
    await new Promise<void>((resolve, reject) => {
      const tx = db.transaction(STORE, 'readwrite');
      tx.objectStore(STORE).delete(key);
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error);
    });
  } catch {
    /* the sweep is housekeeping; failing it costs only space */
  }
}

/**
 * Which way each decision went, by peer.
 *
 * Needed because a decision that outlives its epoch has to be re-sent with the
 * *same* answer -- it was sealed to members who have stood down, and re-sending
 * the opposite would be a different decision entirely. The board cannot supply
 * this: the whole point is that nobody but this device knows it.
 */
type Decisions = Record<string, boolean>;

const loadDecisions = async (): Promise<Decisions> => {
  const raw = await idbGet('decisions');
  try {
    return raw ? (JSON.parse(raw) as Decisions) : {};
  } catch {
    return {};
  }
};

async function rememberDecision(peerUserId: string, like: boolean): Promise<void> {
  const all = await loadDecisions();
  all[peerUserId] = like;
  await idbPut('decisions', JSON.stringify(all));
}

// Keyed by epoch: a seat is for one epoch, and re-deriving is deterministic, so
// this saves the minute rather than changing the outcome.
const epochKeystoreKey = (epoch: number) => `committee:${epoch}`;
/**
 * Primes derived ahead of the epoch that needs them.
 *
 * Keyed by seat as well, unlike the keystore. A keystore is only ever written
 * for an epoch already running, whose committee is settled; these are derived
 * while the draw for their epoch is still open, and a later entrant with a
 * lower ticket can move this device to a different seat -- or off the committee
 * altogether. Primes are a function of the seat, so filing them under the epoch
 * alone would hand the wrong key share to whoever collected them.
 *
 * And by identity. A stored keystore carries the device it belongs to and the
 * engine refuses one that is not its own; a pair of primes carries nothing and
 * is accepted by anyone. Two identities share this database -- restoring from a
 * phrase in the same browser is the ordinary way to get a second one -- so
 * without the user id here a restored device would collect its predecessor's
 * primes and build a key share from a master that is not its own. The epoch
 * stays in front, because that is what the sweep reads.
 */
const primesKey = (epoch: number, seat: number, userId: string) =>
  `primes:${epoch}:${seat}:${userId}`;
/** The epoch whose sweep has already run, so it runs once per boundary. */
let sweptEpoch: number | null = null;

// ------------------------------------------------------------------ board
//
// Four things can happen to a post, and they are not variations on each other:
//
//   accepted   the board took it, or already had it.
//   throttled  the append limiter said "not yet". Clears on its own, and the
//              board says when. Nothing is wrong.
//   refused    the board will never take this post. Retrying is pointless; the
//              post is dropped and everything behind it carries on.
//   full       the board is out of room. Also permanent, but it is not this
//              post's fault and nothing further will fit either.
//
// None of them means the board is serving inconsistent history. That is a fifth
// thing, it comes from the chain verifier and nowhere else, and it is the only
// one that ends the session.

type Delivery =
  | { kind: 'accepted'; reply: Uint8Array }
  | { kind: 'throttled'; afterMs: number }
  | { kind: 'refused'; why: string }
  | { kind: 'full'; why: string };

/** One attempt. Never throws: a dead network is a reason to wait, not to stop. */
async function attempt(bytes: Uint8Array): Promise<Delivery> {
  let res: Response;
  try {
    res = await fetch(`${boardUrl}/append`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/octet-stream' },
      // Copy into a fresh buffer: the wasm heap can move underneath a view when
      // the module next allocates, and fetch reads the body asynchronously.
      body: new Uint8Array(bytes),
    });
  } catch {
    return { kind: 'throttled', afterMs: 0 };
  }
  if (res.ok) return { kind: 'accepted', reply: new Uint8Array(await res.arrayBuffer()) };
  const why = `${res.status} ${await res.text()}`;
  // The board says how long, so there is nothing to guess at.
  if (res.status === 429) {
    const secs = Number(res.headers.get('Retry-After'));
    return { kind: 'throttled', afterMs: Number.isFinite(secs) && secs > 0 ? secs * 1000 : 0 };
  }
  if (res.status === 507) return { kind: 'full', why };
  // 5xx is the board having a bad moment, not a verdict on this post.
  if (res.status >= 500) return { kind: 'throttled', afterMs: 0 };
  return { kind: 'refused', why };
}

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Refused, or refused-shaped: a post that will not become acceptable by waiting. */
class PostRefused extends Error {
  constructor(
    message: string,
    readonly boardFull: boolean,
  ) {
    super(message);
  }
}

/**
 * Send one post, waiting out anything transient.
 *
 * Backoff doubles from a quarter second to five, the same shape the socket
 * reconnect uses, and `Retry-After` overrides it whenever the board offers one.
 */
async function post(bytes: Uint8Array): Promise<Uint8Array> {
  let backoff = 250;
  for (let tries = 1; ; tries++) {
    const out = await attempt(bytes);
    if (out.kind === 'accepted') return out.reply;
    if (out.kind === 'refused') throw new PostRefused(`board rejected the post: ${out.why}`, false);
    if (out.kind === 'full') throw new PostRefused(`board is full: ${out.why}`, true);
    const delay = out.afterMs || backoff;
    // Said once, not on every attempt: under a tight limit this is the normal
    // state of affairs for minutes at a time, and a log line per retry would
    // bury everything else.
    if (tries === 1) log(`the board is throttling posts; holding this one and retrying`, 'warn');
    await wait(delay);
    backoff = Math.min(backoff * 2, 5000);
  }
}

/**
 * `was_new` out of an `AppendReply`.
 *
 * The only place this file reads a wire format itself, and it is worth the
 * exception. A post whose exact content the board already holds is accepted,
 * deduplicated, and *not broadcast* -- so a client waiting for its own record
 * to come back waits for something that is never sent. This is how it finds
 * out, and it is the difference between saying "nothing was added" and hanging.
 *
 * `AppendReply` is `{ seq: u64, hash: [u8;32], posted_at_ms: u64, was_new: bool }`
 * in postcard: two varints either side of thirty-two raw bytes, then one byte.
 * Unrecognisable shapes read as "assume it was new", which degrades to the old
 * behaviour rather than to a wrong claim.
 */
function replyWasNew(reply: Uint8Array): boolean {
  let i = 0;
  const varint = () => {
    for (let shift = 0; shift < 64 && i < reply.length; shift += 7) {
      const b = reply[i++];
      if ((b & 0x80) === 0) return true;
    }
    return false;
  };
  if (!varint()) return true;
  i += 32;
  if (!varint()) return true;
  return i < reply.length ? reply[i] !== 0 : true;
}

/**
 * Subscribe from `fromSeq` and keep the socket alive.
 *
 * On reconnect we resume from the verifier's own position rather than from
 * zero. The verifier lives in the wasm and survives the socket, so its
 * `length` is exactly the next record it will accept -- asking for anything
 * else produces a sequence gap it will correctly refuse.
 */
function connect(fromSeq: number) {
  if (stopped) return;
  const ws = new WebSocket(`${boardUrl.replace(/^http/, 'ws')}/subscribe?from=${fromSeq}`);
  ws.binaryType = 'arraybuffer';
  socket = ws;

  ws.onopen = () => {
    reconnectDelay = 250;
    log(`subscribed from seq ${fromSeq}`);
  };

  ws.onmessage = async (ev) => {
    try {
      await handleFrame(new Uint8Array(ev.data as ArrayBuffer));
    } catch (e) {
      // One failure here is terminal and no other is: the verifier refusing a
      // record means the board served history it cannot have, and nothing after
      // it can be trusted. The verifier latches that, so it is a fact to read
      // rather than a guess from where the exception came from.
      //
      // Everything else -- a post the board would not take, a bad moment in the
      // network -- has nothing to do with whether the history is sound, and
      // closing the socket for good over one would be a permanent answer to a
      // temporary problem. Posting does not even happen on this path any more;
      // this is the belt to that brace.
      const status: ChainStatus | null = device ? JSON.parse(device.chainStatus()) : null;
      if (!status || !status.verified) {
        stopped = true;
        ws.close();
        // Sent before the error, and this is the whole alarm: the rail pip, the
        // red fingerprint and the band across the board screen are all driven
        // by `verified`, and the record that broke it is the one record whose
        // status never reached the main thread by the ordinary route.
        if (status) emit({ type: 'chain', status });
        emit({ type: 'error', text: String(e) });
        return;
      }
      log(`record handling failed, but the history still verifies: ${String(e)}`, 'warn');
    }
  };

  ws.onclose = () => {
    if (stopped) return;
    // Any pair still in flight now has a reconnect inside its measured window.
    // The engine records that so the UI can mark the timing as unreliable
    // rather than presenting a number that silently includes a network stall.
    device?.noteReconnect();
    const next = chainLength();
    log(`connection lost; resuming from seq ${next} in ${reconnectDelay}ms`, 'warn');
    setTimeout(() => connect(next), reconnectDelay);
    reconnectDelay = Math.min(reconnectDelay * 2, 5000);
  };

  ws.onerror = () => ws.close();
}

function chainLength(): number {
  const raw = device?.chainStatus();
  return raw ? (JSON.parse(raw) as ChainStatus).length : 0;
}

/**
 * One frame, verified once, dispatched to whichever engines this device is
 * running. A device serving on the committee is still an ordinary user, so both
 * paths run on the same record rather than one excluding the other.
 */
async function handleFrame(bytes: Uint8Array) {
  if (!device) return;

  const wasPublished = device.hasPublishedProfile();
  const record = JSON.parse(device.onRecord(bytes)) as RecordView;
  retainFrame(record.seq, bytes);
  noteProfileRecord(record, wasPublished);
  emit({ type: 'record', record });
  emit({ type: 'chain', status: JSON.parse(device.chainStatus()) });
  emit({ type: 'directory', entries: JSON.parse(device.directory()) });
  emitProfile();
  emit({
    type: 'onboarding',
    state: { hasPublishedProfile: device.hasPublishedProfile(), profileVersions },
  });
  if (record.pair_id_hex) emitTiming(record.pair_id_hex);
  // Including the frame where it stops. The engine drops a seat by itself when
  // the board's epoch moves past it, and from that instant `isServing()` is
  // false -- so gating on it alone suppressed the single event that says duty
  // has ended, and the card went on claiming a seat in an epoch that finished.
  // The end of a term has to read as an ending, which it cannot do if it is
  // never sent.
  if (device.isServing() || wasServing) emitCommittee();
  wasServing = device.isServing();

  // Catching up on the last record is what makes the clock safe to apply.
  syncClock();

  // Not awaited. Under a rate limit the drain can sit in a backoff for seconds,
  // and everything below -- the clock, the draw, the next record -- would queue
  // behind it. It serialises itself, so calling it again while it runs is free.
  void drainPosts();

  // A record can be somebody else's ticket, which may complete the draw, or the
  // announcement that completes a roster. Both change what this device should
  // be doing next.
  await sortitionLoop();
}

// --------------------------------------------------------- retained frames

/** Bytes held across every retained frame. Kept in step with `frames`. */
let frameBytes = 0;

/**
 * Hold on to a record's bytes, and let the oldest go.
 *
 * A copy, not the view: the frame arrives as a window onto a buffer the socket
 * is free to reuse, and a record read minutes later would otherwise show
 * whatever had landed since.
 *
 * Bounded by bytes as well as by count, and the byte bound is the one that
 * binds. A record was about 1.5 kB when the count was chosen; a profile now
 * carries a megabyte of photos, so five hundred of them is most of a gigabyte
 * held in a worker to service a screen almost nobody opens. This is the same
 * reasoning the board applies to its own rate limiter: once a post can be a
 * megabyte, counting posts stops bounding anything.
 */
function retainFrame(seq: number, bytes: Uint8Array): void {
  const held = frames.get(seq);
  if (held) frameBytes -= held.byteLength;
  frames.set(seq, new Uint8Array(bytes));
  frameBytes += bytes.byteLength;
  // Insertion order is arrival order, which is sequence order.
  for (const oldest of frames.keys()) {
    if (frames.size <= FRAME_CAP && frameBytes <= FRAME_BYTE_CAP) break;
    // Never the one just retained: a single record larger than the whole
    // budget would otherwise evict itself, and the screen that asked for it
    // would say the bytes had aged out a moment after they arrived.
    if (oldest === seq) break;
    frameBytes -= frames.get(oldest)!.byteLength;
    frames.delete(oldest);
  }
}

const HEX = '0123456789abcdef';

function hexOf(bytes: Uint8Array): string {
  let out = '';
  for (const b of bytes) out += HEX[b >> 4] + HEX[b & 15];
  return out;
}

// ------------------------------------------------------- the ordered outbox

/**
 * The post taken out of the queue and not yet accepted.
 *
 * This variable is the whole ordering guarantee, and it exists because
 * `takePost()` *pops*. A post handed over and then lost to a failed fetch is
 * gone from the engine for good, and the round after it would arrive at the
 * other members with a hole in front of it that never fills.
 *
 * So nothing new is ever asked for while something is in hand. On a failure the
 * same bytes are retried; everything behind them stays queued in Rust, in
 * order, untouched. The obvious simplification -- drain the queue into an array
 * and retry whichever ones failed -- is exactly what breaks this: it takes
 * posts out of order and then puts them back in a different one.
 */
let inFlight: Uint8Array | null = null;
/**
 * Posts this file produced that must go out ahead of anything the engine
 * queues. Only the committee key announcement, which the other members need
 * before any round that references it.
 */
const ahead: Uint8Array[] = [];
/** One drainer at a time. Two would each pop, and popping twice is reordering. */
let draining = false;

/**
 * Send everything owed, in order, one at a time, for as long as it takes.
 *
 * Never throws and never needs awaiting: callers say "there may be work" and
 * this decides what that means.
 */
async function drainPosts(): Promise<void> {
  if (draining) return;
  draining = true;
  try {
    for (;;) {
      // Asked for only when nothing is in hand. See `inFlight`.
      if (!inFlight) inFlight = ahead.shift() ?? device?.takePost() ?? null;
      if (!inFlight) return;
      try {
        await post(inFlight);
        inFlight = null;
      } catch (e) {
        if (e instanceof PostRefused && e.boardFull) {
          // Nothing else will fit either, so there is no point walking the rest
          // of the queue to be told the same thing. The post stays in hand: if
          // room appears, the next drain sends it rather than skipping it.
          emit({ type: 'error', text: `${e.message}. This device cannot post until that changes.` });
          return;
        }
        // The board will never take this one. Dropping it is the only way the
        // posts behind it ever go out, and it is not a reason to stop.
        inFlight = null;
        log(e instanceof Error ? e.message : String(e), 'error');
      }
    }
  } finally {
    draining = false;
  }
}

// ------------------------------------------------------------- own profile

/**
 * Keep the count of our own profile posts, and learn which author we are.
 *
 * `fresh` is false for a record whose content the board had already seen, and a
 * replay of a version is not another version. The count is the only thing this
 * has to work out for itself; the profile is read straight from the engine.
 */
function noteProfileRecord(record: RecordView, wasPublished: boolean): void {
  if (!device || record.kind !== 'Profile' || !record.fresh) return;
  if (!wasPublished && device.hasPublishedProfile()) myAuthorHex = record.author_hex;
  if (record.author_hex === myAuthorHex) profileVersions += 1;
}

/**
 * Forget everything that described the identity being replaced.
 *
 * A version count and an author key belong to one person. Carried across a
 * restore they would attribute somebody else's posts to whoever just arrived.
 */
function resetIdentityState(): void {
  profileVersions = 0;
  myAuthorHex = null;
  inFlight = null;
  ahead.length = 0;
  frames.clear();
  frameBytes = 0;
  // The draw belongs to an identity, not to a browser tab. A restore that
  // inherited this would think it had already entered the draw now open and
  // would sit the rest of the epoch out -- and that draw is the only one that
  // decides the next epoch's committee.
  ticketedEpoch = null;
  sweptEpoch = null;
  servedEpoch = null;
  keygenInFlight.clear();
}

/**
 * Our own most recent profile, straight from the engine.
 *
 * `directory()` leaves the asking device out -- right for a list of other
 * people, wrong for pre-filling an editor -- and `myProfile()` is the answer to
 * exactly that. `"null"` is the honest first-run case, not a failure.
 */
function emitProfile(): void {
  if (!device) return;
  emit({ type: 'profile', profile: JSON.parse(device.myProfile()) as MyProfile | null });
}

/**
 * The engine's spelling of a profile.
 *
 * Only the prompts need changing: they come back with the question and category
 * resolved for display, and the wire carries neither -- an id and an answer is
 * the whole of it, which is what makes a question outside the catalogue
 * unpublishable.
 *
 * The photos go over exactly as they arrived. They are data URLs read back from
 * the engine or fresh from the encoder, and the engine strips the prefix itself;
 * decoding and re-encoding them here would spend a megabyte of work to produce
 * the string we already had.
 */
function profileWireJson(p: MyProfile): string {
  return JSON.stringify({
    displayName: p.displayName,
    bio: p.bio,
    // Always present. The engine has no default for it on purpose: a missing
    // age would arrive as zero and be refused as "below the minimum", which
    // tells somebody they are too young when what happened is a bug.
    age: p.age,
    photos: p.photos,
    prompts: p.prompts.map((q) => ({ id: q.id, answer: q.answer })),
  });
}

function emitTiming(pairId: string) {
  if (!device) return;
  const raw = device.timing(pairId);
  emit({ type: 'timing', pairId, timing: raw === 'null' ? null : JSON.parse(raw) });
}

function emitCommittee() {
  if (!device) return;
  const raw = device.committeeStatus();
  emit({ type: 'committee', status: raw === 'null' ? null : JSON.parse(raw) });
}

// --------------------------------------------------------------- sortition

/**
 * Run the prime search somewhere else and wait for the answer.
 *
 * The `await` is the point: this worker's event loop stays free while the other
 * one burns a minute of CPU, so board frames keep being verified and whatever
 * the person does meanwhile is handled at once rather than after. Under
 * sortition somebody can be drawn mid-decision, and that decision must not sit
 * in a queue behind a key search.
 */
function derivePrimes(seedHex: string, bits: number): Promise<{ pHex: string; qHex: string }> {
  return new Promise((resolve, reject) => {
    const w = new Worker(new URL('./keygen.worker.ts', import.meta.url), { type: 'module' });
    w.onmessage = (ev: MessageEvent<KeygenReply>) => {
      w.terminate();
      if (ev.data.ok) resolve({ pHex: ev.data.pHex, qHex: ev.data.qHex });
      else reject(new Error(ev.data.error));
    };
    w.onerror = (e) => {
      w.terminate();
      reject(new Error(`key generation failed: ${e.message}`));
    };
    w.postMessage({ seedHex, bits } satisfies KeygenRequest);
  });
}

function emitSortition(): SortitionStatus | null {
  if (!device) return null;
  const status = JSON.parse(device.sortitionStatus()) as SortitionStatus;
  emit({ type: 'sortition', status });
  return status;
}

/**
 * Whether this device has read the log to the end.
 *
 * An epoch's committee is a function of the whole log before it, and asking for
 * one from a partial replay does not give a partial answer -- it gives a wrong
 * one, computed against an anchor that lands too early, and the engine settles
 * on it. A device that asked mid-replay would then see no committee for the
 * rest of the epoch, silently, with six entrants sitting in front of it.
 *
 * This matters more than it looks, because the engine's own clock is not gated
 * the same way: board time is applied before the catch-up check, so the epoch
 * can turn over while records from the epoch before are still arriving. Every
 * question this file asks about the draw goes through here first.
 */
const caughtUp = () => headSeen && chainLength() >= boardLenSeen;

/**
 * The whole of this device's relationship with the draw.
 *
 * Run after every record and every clock poll. Nothing in it is a choice: it
 * enters because everyone enters, it prepares because it was drawn, and it
 * serves only if drawn.
 */
async function sortitionLoop(): Promise<void> {
  // Nothing about the draw is knowable before the board's clock is, or before
  // the log this device is drawing against has been read to the end.
  if (!device || !caughtUp()) return;
  // A pass that arrives while one is running is remembered rather than dropped.
  // The pass that matters most is the one right after the boundary -- it is
  // what installs a share prepared last epoch -- and it is also the one most
  // likely to collide, because the previous pass is usually still posting a
  // ticket at that moment. Dropping it outright pushed the whole payoff of
  // preparing ahead out to the next poll.
  if (loopBusy) {
    // Still say what the draw looks like. A pass can sit for minutes inside
    // `post`, which retries for as long as the board keeps refusing, and every
    // pass behind it used to return before reaching the one line that publishes
    // the draw -- so a device that could not post also stopped reporting, and
    // its own sidebar froze on an epoch that had already ended. The status is
    // read from the engine, not from anything the stuck pass is holding.
    emitSortition();
    loopAgain = true;
    return;
  }
  loopBusy = true;
  // Nothing in here may throw out of this function. It runs from the socket
  // handler, where a thrown error means the board served an inconsistent
  // history and the connection is closed for good -- and a ticket that failed
  // to POST is not that. It is a thing to try again on the next poll.
  try {
    const status = emitSortition();
    if (!status) return;

    // Taking up a seat and preparing the next one come first, and neither is
    // awaited, so both are started from a status read a moment ago rather than
    // one that has been sitting behind a network call. Entering the draw is the
    // slow step -- `post` retries through throttling for as long as it takes --
    // and putting it first meant the pass immediately after a boundary, the one
    // that installs a share prepared last epoch, waited behind it. That is the
    // entire payoff of preparing ahead, queued behind a ticket for an epoch
    // that has not started yet.

    // 1. Serve, if drawn for the epoch now running. Not awaited: without a
    // prepared share this still takes a minute, and the rest of this loop --
    // and every other command -- has to keep running.
    const seat = device.drawnSeat();
    if (
      seat !== undefined &&
      servedEpoch !== status.epoch &&
      !keygenInFlight.has(serveKey(status.epoch, seat))
    ) {
      void beginServing(seat, status.epoch);
    }

    // 2. Derive next epoch's key share now, during this one. This is what the
    // whole lookahead buys: a committee that serves from its first second
    // instead of spending a minute of its term searching for primes.
    //
    // Speculative on purpose. The draw for the next epoch is still open, so a
    // later entrant with a lower ticket can take this seat -- in which case the
    // work is discarded and nothing else happens. Nothing is announced and no
    // duty is taken up here; this only fills a cache.
    if (device.upcomingSeat() !== undefined) void prepareUpcoming();

    // 3. Standing down needs no call: the device drops a seat itself once the
    // board's epoch moves past it, and the committee event reports that.

    // 4. Nothing before this epoch will ever be needed again. Ahead of the
    // posts below, because it is the one step that touches key material and it
    // should not be skipped by a post the board refuses.
    await sweepCaches(status.epoch);

    // 5. Enter the draw now open, which is the one for the *next* epoch. The
    // epoch already running was drawn an epoch ago and cannot be joined --
    // `undefined` means already entered, or the seed is not settled yet, and
    // both are ordinary. The next poll tries again.
    if (ticketedEpoch !== status.next_epoch) {
      const drawnFor = status.next_epoch;
      const ticket = device.ticketPost();
      if (ticket) {
        await post(ticket);
        // Only if the boundary did not roll underneath the post. A ticket
        // declaring epoch E is counted only when it lands *during* E-1, so one
        // that was in flight across the boundary is dropped by every device
        // including this one -- and marking it entered would close the guard
        // and sit the device out of the only draw that decides E's committee.
        // A post can sit in backoff for seconds under a rate limit, so this is
        // not a narrow window.
        const now = JSON.parse(device.sortitionStatus()) as SortitionStatus;
        if (now.next_epoch === drawnFor) {
          ticketedEpoch = drawnFor;
          log(`entered the draw for epoch ${drawnFor}`);
        } else {
          log(`the epoch turned while entering the draw for ${drawnFor}; entering ${now.next_epoch}`, 'warn');
          loopAgain = true;
        }
      }
    }

    // 6. Decisions sealed to a committee that has since stood down.
    await resubmitStale();
  } catch (e) {
    log(`draw step deferred: ${e instanceof Error ? e.message : String(e)}`, 'warn');
  } finally {
    loopBusy = false;
    if (loopAgain) {
      loopAgain = false;
      // Queued rather than recursed, so a run of collided passes cannot build a
      // stack, and so the awaited caller is not made to wait for work it did
      // not ask for.
      setTimeout(() => void sortitionLoop(), 0);
    }
  }
}

/**
 * Search for next epoch's primes now, and put them where the boundary can find
 * them.
 *
 * Only the primes. `installCommitteeKeys` builds the committee identity against
 * the epoch the *engine* is currently in, so calling it now would produce a key
 * share belonging to this epoch rather than the next one -- keys nobody else on
 * the incoming committee would agree with. The expensive half is the prime
 * search, and that is the half that can be done early; installing them is
 * arithmetic and happens at the boundary.
 *
 * Nothing here announces anything or takes up a duty. If the seat moves before
 * the epoch turns, the work is simply never collected.
 */
async function prepareUpcoming(): Promise<void> {
  // Captured, for the same reason `beginServing` captures it: a restore swaps
  // the engine out while this is suspended in the search, and primes derived
  // from one master must never be filed where another will collect them.
  const mine = device;
  if (!mine) return;
  // The epoch, the seat and the seed, with nothing awaited in between. All
  // three are relative to the board's current epoch, and `upcomingCommitteeSeed`
  // resolves that epoch itself at the moment it is called -- so an await
  // anywhere in here could take a seed for E+2 and file it under E+1. That is
  // not a wasted minute, it is a key share that is wrong in a way nothing later
  // can detect: the seat is announced from the keystore rather than from the
  // draw, first announcement wins everywhere, and the true holder's is
  // discarded. No device's roster would complete, and every decision on the
  // board would stall for that epoch.
  const seat = mine.upcomingSeat();
  if (seat === undefined) return;
  const epoch = (JSON.parse(mine.sortitionStatus()) as SortitionStatus).next_epoch;
  const seedHex = mine.upcomingCommitteeSeed(seat);

  const key = prepKey(epoch, seat);
  if (keygenInFlight.has(key)) return;
  keygenInFlight.add(key);
  try {
    // Cheap, and worth it: a reload during the epoch would otherwise search
    // again for something already on disk.
    if (await idbGet(primesKey(epoch, seat, mine.userId()))) return;
    log(`drawn for seat ${seatLabel(seat)} in epoch ${epoch}; preparing its key share a full epoch early`);
    const { pHex, qHex } = await derivePrimes(seedHex, paillierBits);
    // Filed against the seat as well as the epoch, and unconditionally: these
    // primes are exactly what that (epoch, seat) needs, whatever has happened
    // to the draw meanwhile. The draw for `epoch` stays open for the rest of
    // this one, so a later entrant with a lower ticket can move this device to
    // another seat -- in which case this entry is simply never collected, and
    // the entry for the seat it did get is derived separately.
    // Not if the engine was replaced meanwhile: these primes belong to an
    // identity that is no longer the one this worker is running.
    if (device !== mine) return;
    await idbPut(primesKey(epoch, seat, mine.userId()), JSON.stringify({ pHex, qHex }));
    log(`key share for epoch ${epoch} is ready and waiting`);
  } catch (e) {
    // Nothing is lost. The boundary falls back to searching then, which is
    // exactly what happened before the draw ran ahead.
    log(`preparing next epoch's key share failed: ${e instanceof Error ? e.message : String(e)}`, 'warn');
  } finally {
    keygenInFlight.delete(key);
  }
}

/**
 * Take up a seat this device was drawn for.
 *
 * Three ways in, in order of how much work is left: a keystore already built
 * for this epoch, primes derived during the epoch before, or a search starting
 * now. The last is the pre-lookahead path and still has to exist -- a device
 * that joined mid-epoch, or reloaded, or was drawn while its browser was shut,
 * arrives with nothing prepared.
 *
 * The seat *and the epoch* are re-checked after any search. A minute is long
 * enough for the boundary to have rolled, and `installCommitteeKeys` stamps the
 * epoch the engine is in when it returns, not the one the seed was taken for --
 * so a search that straddles a boundary yields a share stamped E+1 built from
 * E's seed. That share is not reproducible: a reload re-derives from E+1's seed
 * and gets a different key, which can never take the slot, because the
 * announcement it already published wins. Checking the seat alone does not
 * catch it, since a committee of three hands out the same index again about a
 * third of the time.
 */
async function beginServing(seat: number, epoch: number): Promise<void> {
  const mine = device;
  if (!mine) return;
  const key = serveKey(epoch, seat);
  keygenInFlight.add(key);
  /**
   * Still the same seat, in the same epoch, on the same device.
   *
   * The device check is not paranoia: a restore replaces the engine wholesale
   * while this function is suspended in a minute-long search, and the module
   * variable it would otherwise read is by then somebody else's identity. It
   * would install a key share derived from one master into another.
   */
  const stillOurs = () =>
    device === mine &&
    mine.drawnSeat() === seat &&
    (JSON.parse(mine.sortitionStatus()) as SortitionStatus).epoch === epoch;
  /**
   * Say we are serving before we can serve, so the interface can describe the
   * wait instead of showing nothing at all.
   *
   * Deferred until there is something to wait for. `assignDuty` cannot be
   * undone from this side, and the engine only clears a duty whose keys were
   * actually installed -- so an attempt that announces itself and then fails
   * leaves a device claiming a seat it does not hold for the rest of the
   * epoch. On the prepared path there is nothing to describe: the install is
   * the next line. On a cold search there is a minute of it, and that is the
   * case this exists for.
   */
  const declareDuty = () => {
    mine.assignDuty(seat);
    emitCommittee();
  };
  /**
   * Take the claim back, if there is nothing live behind it.
   *
   * `assignDuty` has no inverse and the engine only sheds a duty whose keys
   * were installed, so an attempt that announces itself and then fails would
   * otherwise leave the device claiming a seat for good -- reporting duty on
   * every record, with a key search that is not running.
   *
   * `standDown` clears the member as well, so it must not fire while a later
   * epoch's seat is live: a search for E can still be suspended when E+1
   * installs from a share prepared for it, and this is the path that would
   * tear that one down. Comparing against the epoch actually being served is
   * what makes it safe.
   */
  const retract = () => {
    if (device !== mine) return;
    const nowEpoch = (JSON.parse(mine.sortitionStatus()) as SortitionStatus).epoch;
    if (servedEpoch === nowEpoch) return;
    mine.standDown();
    emitCommittee();
  };
  try {
    // The announcement is queued in the same breath as the engine that will
    // start owing rounds -- no `await` in between, so no record can be handled
    // and no round can be queued ahead of the keys it is computed under. The
    // other two members need this post first or the rounds mean nothing to them.
    const queueAnnouncement = () => {
      const announcement = mine.committeeAnnouncementPost();
      if (announcement) ahead.push(announcement);
    };

    // A keystore already built for this epoch, from earlier in it.
    let installed = false;
    const cached = await idbGet(epochKeystoreKey(epoch));
    if (cached && stillOurs()) {
      try {
        declareDuty();
        mine.serveOnCommittee(cached, POOL_SIZE);
        queueAnnouncement();
        installed = true;
      } catch (e) {
        // A stored share the engine will not take -- wrong identity, wrong
        // epoch. Falling through to derive is the whole point: without it one
        // bad entry removes a drawn member for the entire epoch while the
        // interface describes a key search that is not happening.
        log(`the stored key share for epoch ${epoch} was refused; deriving again`, 'warn');
        await idbDelete(epochKeystoreKey(epoch));
      }
    }

    if (!installed) {
      // Derived during the epoch before this one, if this device was drawn
      // early enough to have done it. This is the fast path the lookahead
      // exists for: what is left is arithmetic, not a prime search.
      const prepared = await idbGet(primesKey(epoch, seat, mine.userId()));
      let pHex: string;
      let qHex: string;
      if (prepared) {
        ({ pHex, qHex } = JSON.parse(prepared) as { pHex: string; qHex: string });
        log(`serving seat ${seatLabel(seat)} in epoch ${epoch} from a key share prepared last epoch`);
      } else {
        log(`drawn for seat ${seatLabel(seat)} in epoch ${epoch}; deriving a key share`);
        declareDuty();
        const seedHex = mine.committeeSeed(seat);
        ({ pHex, qHex } = await derivePrimes(seedHex, paillierBits));
      }
      // Guards the install *and* the write. A share stamped with the wrong
      // epoch cached here would be re-installed from disk on every reload, so
      // the check has to gate the cache and not just this attempt.
      if (!stillOurs()) {
        log('key share ready, but this device no longer holds that seat in that epoch', 'warn');
        retract();
        return;
      }
      // Immediately before the install, so nothing can come between the claim
      // and the keys that make it true.
      declareDuty();
      const keystoreJson = mine.installCommitteeKeys(seat, pHex, qHex, POOL_SIZE);
      queueAnnouncement();
      await idbPut(epochKeystoreKey(epoch), keystoreJson);
      // The primes have been spent. Everything they can produce is in the
      // keystore, and they are the same secret in a less obvious wrapper --
      // there is no reason to keep a second copy lying about until the next
      // boundary sweeps it.
      if (prepared) await idbDelete(primesKey(epoch, seat, mine.userId()));
    }
    // Only now. Every path above can fail, and a device that says it took up a
    // seat it did not take up never tries again.
    servedEpoch = epoch;

    // Catching the engine up on this epoch can leave it owing rounds; those are
    // queued rather than posted, and go out behind the announcement.
    await drainPosts();
    emitCommittee();
    log(`serving as committee member ${seatLabel(seat)}`);
  } catch (e) {
    emit({ type: 'error', text: e instanceof Error ? e.message : String(e) });
    // Whatever went wrong, this device did not take up the seat, and it must
    // not go on saying it did.
    retract();
  } finally {
    keygenInFlight.delete(key);
  }
}

/**
 * Let go of key material for epochs that are over.
 *
 * Not housekeeping. The engine refuses a keystore stamped with any epoch but
 * the current one, so a past entry can never be used again -- what it can be is
 * read. Each one holds that epoch's Paillier secret, and the board keeps every
 * sealed submission forever, so an archive of every share this device has ever
 * held turns one later compromise of the browser into plaintext for every pair
 * it ever served. The privacy of a pair rests on one member of three staying
 * honest for one epoch; keeping the keys afterwards quietly extends that to
 * every epoch at once.
 *
 * Everything before the current epoch goes. The current one stays because a
 * reload inside it still needs its share, and the next one stays because that
 * is what was prepared ahead.
 */
async function sweepCaches(epoch: number): Promise<void> {
  if (sweptEpoch === epoch) return;
  sweptEpoch = epoch;
  try {
    for (const key of await idbKeys()) {
      const m = /^(?:committee|primes):(\d+)/.exec(key);
      if (m && Number(m[1]) < epoch) await idbDelete(key);
    }
  } catch {
    // Storage is unavailable or full. Nothing here is load-bearing.
  }
}

/**
 * Re-send decisions whose committee has stood down.
 *
 * Only unresolved ones. A pair that finished stays finished: somebody who was
 * passed on would otherwise be put through it again every epoch.
 */
async function resubmitStale(): Promise<void> {
  if (!device) return;
  const peers = device.stalePeers();
  if (peers.length === 0 || !device.rosterReady()) return;
  const decisions = await loadDecisions();
  let sent = 0;
  try {
    for (const peer of peers) {
      const like = decisions[peer];
      if (like === undefined) {
        // Storage was cleared under us. Re-sending a guess would be inventing
        // somebody's answer, so this waits for them to decide again. Not
        // counted: nothing was sent, and the announcement is about what moved.
        log('a decision from a past epoch cannot be re-sent: this device no longer holds it', 'warn');
        continue;
      }
      await post(device.submit(peer, like));
      sent += 1;
      log('re-sent a decision that outlived its committee');
    }
  } finally {
    // In `finally` so a post that fails part-way through still announces the
    // ones that did land. Saying nothing there would leave the interface
    // claiming less than the board holds.
    if (sent > 0) emit({ type: 'resubmitted', count: sent });
  }
}

/**
 * The board's clock, on a timer.
 *
 * Not optional plumbing. An epoch's seed is anchored on the last record before
 * it began, which is only settled once something lands inside the epoch -- and
 * the first thing to land would be a ticket, which cannot be drawn until the
 * seed is settled. Seeing that the board is past the boundary breaks the
 * deadlock: no later record can fall before it, so the anchor is final.
 */
async function fetchHead(): Promise<void> {
  if (!device) return;
  try {
    const res = await fetch(`${boardUrl}/head`);
    if (!res.ok) return;
    const info = (await res.json()) as { board_now_ms?: number; len?: number };
    // Both, or neither. The length is what stops the anchor being fixed against
    // a half-read log, and a reply carrying a clock without one would have this
    // device call `noteBoardTime(now, 0)` -- which passes the catch-up test
    // trivially and pins the epoch's anchor near the start of the log. Every
    // entrant then looks as though it registered too late, for the rest of the
    // epoch, with nothing anywhere reporting a fault.
    if (typeof info.len === 'number' && typeof info.board_now_ms === 'number') {
      boardLenSeen = Math.max(boardLenSeen, info.len);
      lastBoardNowMs = Math.max(lastBoardNowMs, info.board_now_ms);
      headFetched = true;
    }
  } catch {
    // Offline. The socket says so loudly enough; the next tick tries again.
  }
  syncClock();
}

/**
 * Hand the device the board's clock, and how long the board says its log is.
 *
 * The length is not decoration. `noteBoardTime` is where an epoch's anchor gets
 * fixed, from the last record seen at that moment, and it is fixed once and
 * never revisited -- so a device told the time mid-replay would anchor the
 * epoch near the start of the log, every entrant would then look like it
 * registered too late, and it would see no committee for the rest of that
 * epoch, with six people in front of it and no error anywhere. Passing the
 * length lets the engine tell "caught up" from "still reading" and decline to
 * fix an anchor it is not yet entitled to.
 */
function syncClock(): void {
  if (!device || !headFetched) return;
  // Both values from the same `/head`. The length is what the engine compares
  // against its own position to decide whether the anchor is safe to fix.
  device.noteBoardTime(BigInt(lastBoardNowMs), BigInt(boardLenSeen));
  headSeen = true;
}

async function pollHead(): Promise<void> {
  await fetchHead();
  await sortitionLoop();
}

function startHeadPoll(epochDurationMs: number): void {
  if (pollTimer !== null) clearInterval(pollTimer);
  // Often enough to notice a boundary well inside an epoch, capped so a
  // three-day schedule is not polled pointlessly.
  const every = Math.min(15000, Math.max(2000, Math.round(epochDurationMs / 40)));
  pollTimer = setInterval(() => void pollHead(), every) as unknown as number;
  void pollHead();
}

// --------------------------------------------------------------- commands

async function handle(cmd: Command) {
  switch (cmd.type) {
    case 'init': {
      await init();
      boardUrl = cmd.boardUrl.replace(/\/$/, '');
      paillierBits = cmd.paillierBits;
      const master = cmd.keystoreJson
        ? (JSON.parse(cmd.keystoreJson).master_hex as string)
        : undefined;
      // No epoch argument: it is a function of the board's clock and the
      // published schedule. A device carrying its own idea of the epoch could
      // seal a decision to a committee that has already stood down.
      device = new WasmDevice(master, JSON.stringify(cmd.config), cmd.paillierBits);
      resetIdentityState();

      // Subscribe before registering, so our own registration comes back to us
      // and the local view matches what everyone else sees.
      //
      // The board's clock is deliberately NOT read before this. An epoch's
      // anchor is the last record before it began, and handing the device a
      // time while it holds no records at all settles that anchor against an
      // empty log -- after which every entrant looks like it registered too
      // late and the device sees no committee at all, for the whole epoch.
      // `sortitionLoop` is what must wait for the clock, not the replay.
      connect(0);
      await post(device.registrationPost());
      emit({ type: 'ready', userId: device.userId(), keystoreJson: device.keystoreJson() });
      startHeadPoll(cmd.config.epochDurationMs);
      break;
    }

    case 'restore': {
      await init();
      boardUrl = cmd.boardUrl.replace(/\/$/, '');
      paillierBits = cmd.paillierBits;
      device = WasmDevice.fromPhrase(cmd.phrase, JSON.stringify(cmd.config), cmd.paillierBits);
      resetIdentityState();
      // The clock comes after the replay, not before it -- see `init`.
      connect(0);
      await post(device.registrationPost());
      emit({ type: 'ready', userId: device.userId(), keystoreJson: device.keystoreJson() });
      startHeadPoll(cmd.config.epochDurationMs);
      break;
    }

    case 'revealPhrase': {
      if (!device) throw new Error('not initialised');
      emit({ type: 'phrase', words: device.recoveryPhrase().split(' ') });
      break;
    }

    case 'postProfile': {
      if (!device) throw new Error('not initialised');
      // Built before it is posted, so a profile the engine refuses never
      // reaches the board and never becomes what this device thinks it has
      // published.
      const bytes = device.profilePost(profileWireJson(cmd.profile));
      if (!replyWasNew(await post(bytes))) {
        // The board already holds this exact profile from an earlier post, so
        // it appended nothing and will broadcast nothing. A screen waiting for
        // its own record to come back would wait for good.
        emit({ type: 'profileUnchanged' });
        log('that profile is already on the board from an earlier post; nothing was added');
      }
      break;
    }

    case 'submit': {
      if (!device) throw new Error('not initialised');
      if (!device.rosterReady()) throw new Error('there is no committee to send this to');
      // Kept before the post, not after: a decision that reaches the board and
      // is not remembered here cannot be re-sent when its epoch ends.
      await rememberDecision(cmd.peerUserId, cmd.like);
      // A like and an ignore are the same call and the same traffic. If the two
      // took different paths here, an observer could tell them apart by timing
      // alone and the protocol would be pointless.
      await post(device.submit(cmd.peerUserId, cmd.like));
      break;
    }

    case 'recordBytes': {
      // Answered from memory or not at all. Nothing here decodes, and nothing
      // here asks the board -- the inspector works with the network gone.
      const held = frames.get(cmd.seq);
      emit({ type: 'recordBytes', seq: cmd.seq, hex: held ? hexOf(held) : null });
      break;
    }

    case 'refresh': {
      if (!device) break;
      emit({ type: 'directory', entries: JSON.parse(device.directory()) });
      emitProfile();
      emit({ type: 'chain', status: JSON.parse(device.chainStatus()) });
      emit({
        type: 'onboarding',
        state: { hasPublishedProfile: device.hasPublishedProfile(), profileVersions },
      });
      emitCommittee();
      emitSortition();
      break;
    }
  }
}

self.onmessage = async (ev: MessageEvent<Command>) => {
  try {
    await handle(ev.data);
  } catch (e) {
    emit({ type: 'error', text: e instanceof Error ? e.message : String(e) });
  }
};

export type PhraseFault = 'unknown_word' | 'word_count' | 'checksum' | 'truncated_wordlist';

export interface PhraseCheck {
  ok: boolean;
  /** Which kind of failure. `truncated_wordlist` means the phrase was produced
   *  by software using a cut-down copy of the word list -- a bug in whatever
   *  generated it, not something its owner can fix. Say so, rather than telling
   *  a person their own phrase is invalid. */
  kind?: PhraseFault;
  error?: string;
  /** Present only for `unknown_word`. Nothing to underline otherwise. */
  word_index?: number;
}

/** Validate a phrase without acting on it, for live feedback while typing. */
export function checkPhrase(phrase: string): PhraseCheck {
  return JSON.parse(validatePhrase(phrase));
}

/**
 * Assert at startup that autocomplete and validation are backed by the whole
 * 2048-word list.
 *
 * A UI that kept its own truncated copy would pass every other check and fail
 * only when somebody tried to restore -- so this fails loudly, early, in the
 * one place it is cheap to notice.
 */
export function assertWordlistIntact(): void {
  const n = wordlistSize();
  if (n !== 2048) throw new Error(`word list is ${n} words, expected 2048`);
  if (wordCandidates('zeb').join() !== 'zebra') {
    throw new Error('word list is missing its far end; a truncated copy is in use');
  }
}

/** Autocomplete candidates for one word. Four characters identify one. */
export function completeWord(prefix: string): string[] {
  return wordCandidates(prefix);
}

// -------------------------------------------------------------- the prompts

/**
 * The fixed set of questions, straight from the engine.
 *
 * Read rather than restated. The wire carries a prompt's number and nothing
 * else, so a list kept here would not merely drift -- it would offer questions
 * that cannot be published, and the failure would land on whoever had just
 * finished writing an answer.
 *
 * Fetched once: it is compiled into the wasm and cannot change under us.
 */
let catalogue: PromptDef[] | null = null;

export function promptCatalogue(): PromptDef[] {
  catalogue ??= JSON.parse(promptCatalogueJson()) as PromptDef[];
  return catalogue;
}

export function promptById(id: number): PromptDef | null {
  return promptCatalogue().find((p) => p.id === id) ?? null;
}

/** The categories, in the order the engine lists them. */
export function promptCategories(): string[] {
  return [...new Set(promptCatalogue().map((p) => p.category))];
}

// ------------------------------------------------------------ profile limits
//
// These mirror `mm_wire::payload`, and they are *byte* limits, not character
// limits -- a name in a script with multi-byte codepoints gets fewer
// characters. Counting characters here would let a form that looks within its
// limit produce a post the engine refuses, which is the one failure mode this
// whole surface exists to prevent: it would land after somebody had written
// three prompt answers.

export const LIMITS = {
  displayName: 64,
  bio: 512,
  photos: 6,
  /** WebP bytes in one photo, decoded. */
  photoBytes: 200 * 1024,
  /**
   * WebP bytes across the whole gallery. The one that binds.
   *
   * Six modest photos or two excellent ones, and the person chooses which. A
   * form that showed only the per-photo cap would let somebody spend the
   * megabyte without ever being told there was one.
   */
  photosBytes: 1024 * 1024,
  prompts: 3,
  promptAnswer: 300,
  minAge: 18,
  maxAge: 120,
} as const;

const encoder = new TextEncoder();

/**
 * The decoded size of a photo, from its data URL, without decoding it.
 *
 * Base64 is four characters per three bytes, so this is arithmetic on a length
 * and a padding character. Actually decoding a megabyte of gallery on every
 * render to find out how big it is would be work done for nothing.
 */
export function photoBytes(dataUrl: string): number {
  const i = dataUrl.indexOf(',');
  const b64 = i >= 0 ? dataUrl.slice(i + 1) : dataUrl;
  if (!b64) return 0;
  const pad = b64.endsWith('==') ? 2 : b64.endsWith('=') ? 1 : 0;
  return Math.max(0, Math.floor((b64.length * 3) / 4) - pad);
}

/**
 * Whether a photo really is a WebP, checked the way the engine checks it.
 *
 * `RIFF` at 0 and `WEBP` at 8, which is twelve bytes: the first sixteen base64
 * characters and no more. The engine refuses anything else, and it is right to
 * -- these bytes are handed to an image decoder by every device that replays
 * the board, and what happens next should depend on what we said it was rather
 * than on what the decoder sniffs.
 */
export function isWebpBase64(dataUrl: string): boolean {
  const i = dataUrl.indexOf(',');
  const b64 = i >= 0 ? dataUrl.slice(i + 1) : dataUrl;
  if (b64.length < 16) return false;
  let head: string;
  try {
    head = atob(b64.slice(0, 16));
  } catch {
    return false;
  }
  return head.slice(0, 4) === 'RIFF' && head.slice(8, 12) === 'WEBP';
}

/** How much of a limit a string uses. Bytes, because that is what is checked. */
export function byteLength(s: string): number {
  return encoder.encode(s).length;
}

/** Trim a string to fit a byte limit without splitting a codepoint. */
export function clampBytes(s: string, limit: number): string {
  if (byteLength(s) <= limit) return s;
  let out = s;
  while (out.length > 0 && byteLength(out) > limit) out = out.slice(0, -1);
  // The loop cuts by UTF-16 unit, so it can stop between the halves of a
  // surrogate pair -- and `TextEncoder` prices a lone half at three bytes
  // rather than the four its pair costs, so the count says the string fits.
  // It does not: `JSON.stringify` emits the half as a literal \uD83D escape
  // and the engine's parser refuses it before it ever measures anything. One
  // emoji at the end of a full field would make every save fail.
  if (/[\uD800-\uDBFF]$/.test(out)) out = out.slice(0, -1);
  return out;
}

/**
 * Blank as the *engine* sees it.
 *
 * Rust's `trim` follows the Unicode White_Space property. JavaScript's `\s` and
 * `String.prototype.trim` do not include U+0085 NEXT LINE -- verified, not
 * assumed -- so an answer of nothing but a NEL looks present here and empty
 * over there, and the post is refused after the writing is done. U+0085 is
 * therefore spelled out. `\s` covers the rest, plus U+FEFF, which Rust does not
 * treat as space; erring towards "blank" is the safe direction, since the worst
 * case is a value the engine would have taken being left out.
 */
export function blank(s: string): boolean {
  return /^[\s\u0085]*$/.test(s);
}

/**
 * Control characters, which the engine refuses in a name or a photo url.
 *
 * They cannot be typed, only pasted, so they are removed on the way in rather
 * than reported: there is nothing useful to tell somebody about a character
 * they cannot see.
 */
export function stripControl(s: string): string {
  // The Cc category, which is what `char::is_control()` means on the other side.
  return s.replace(/[\u0000-\u001F\u007F-\u009F]/g, '');
}

/**
 * The same checks the engine makes, before anything is sent.
 *
 * Returns the first thing wrong, or null. The form is built so this cannot
 * fail; it is here because "cannot fail" is a claim about the form, and the
 * cost of it being wrong is somebody's work.
 */
export function profileFault(p: MyProfile): string | null {
  if (blank(p.displayName)) return 'a display name is required';
  if (byteLength(p.displayName) > LIMITS.displayName) return 'the display name is too long';
  if (stripControl(p.displayName) !== p.displayName) return 'the display name has control characters';
  if (byteLength(p.bio) > LIMITS.bio) return 'the bio is too long';
  if (!Number.isInteger(p.age)) return 'an age is required';
  if (p.age < LIMITS.minAge || p.age > LIMITS.maxAge) return 'the age is out of range';
  if (p.photos.length > LIMITS.photos) return 'too many photos';
  // Bytes of image, not characters of url. The picker cannot produce a photo
  // that fails any of these -- it re-encodes until it fits -- which is exactly
  // why they are asserted here, since the cost of the picker being wrong is a
  // gallery somebody has just spent five minutes cropping.
  let gallery = 0;
  for (const photo of p.photos) {
    const n = photoBytes(photo);
    if (n === 0) return 'a photo has no image in it';
    if (!isWebpBase64(photo)) return 'a photo is not a WebP image';
    if (n > LIMITS.photoBytes) return 'a photo is over the per-photo size limit';
    gallery += n;
  }
  if (gallery > LIMITS.photosBytes) return 'the photos are over the total size limit';
  if (p.prompts.length > LIMITS.prompts) return 'too many prompts';
  const ids = new Set<number>();
  for (const q of p.prompts) {
    if (!promptById(q.id)) return 'that prompt is not in the catalogue';
    if (ids.has(q.id)) return 'the same prompt is answered twice';
    ids.add(q.id);
    if (blank(q.answer)) return 'a prompt has no answer';
    if (byteLength(q.answer) > LIMITS.promptAnswer) return 'a prompt answer is too long';
  }
  return null;
}