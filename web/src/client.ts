/**
 * Main-thread API. Wraps the worker in something a component can hold.
 *
 * Everything expensive happens on the other side of `postMessage`, so nothing
 * here blocks paint. This file deliberately contains no protocol logic: it
 * routes events and persists a keystore, and that is all.
 */

import type {
  BoardConfig,
  ChainStatus,
  Command,
  CommitteeStatus,
  Onboarding,
  PairProgress,
  DirectoryEntry,
  Event,
  MyProfile,
  Prompt,
  PromptDef,
  PromptView,
  RecordView,
  SortitionStatus,
  Timing,
} from './worker';

export type {
  BoardConfig,
  ChainStatus,
  CommitteeStatus,
  DirectoryEntry,
  MyProfile,
  Onboarding,
  PairProgress,
  Prompt,
  PromptDef,
  PromptView,
  RecordView,
  SortitionStatus,
  Timing,
};

export interface ClientState {
  ready: boolean;
  userId: string | null;
  /**
   * Present only while this device is serving on the committee.
   *
   * `null` is the ordinary case and means nothing is missing -- everyone is a
   * user, and sortition occasionally adds this on top for an epoch. There is no
   * "role" here on purpose: a device that could choose to join the committee
   * would break the security outright.
   */
  committee: CommitteeStatus | null;
  /**
   * The draw, and whether a committee exists to seal decisions to.
   *
   * Null until the first `/head` poll answers. `decisions_available: false` is
   * an ordinary state on a small board, not a fault.
   */
  sortition: SortitionStatus | null;
  /** Whether the board holds a profile from us. The screen a returning or
   *  restored user should land on is derived from this, not remembered. */
  hasPublishedProfile: boolean;
  /**
   * Our own published profile, as the board holds it.
   *
   * `null` while nothing has read it back yet, and also when there is genuinely
   * none -- `hasPublishedProfile` is what tells the two apart. Never assume the
   * second: an editor pre-filled from a wrong assumption would publish a blank
   * version over a real one.
   */
  profile: MyProfile | null;
  /** How many versions of our profile the board holds. Every one is permanent. */
  profileVersions: number;
  /**
   * Bumped when a profile post added nothing because the board already held it.
   *
   * A counter rather than a flag: two identical attempts in a row are two
   * events, and a flag would only report the first.
   */
  profileUnchanged: number;
  /**
   * The last re-send announcement: how many decisions went to a new committee,
   * and how many announcements have arrived.
   *
   * `seq` for the same reason `profileUnchanged` is a counter -- two reconnects
   * can re-send the same number of decisions, and a bare count would look like
   * nothing had changed the second time.
   */
  resubmitted: { seq: number; count: number };
  chain: ChainStatus;
  directory: DirectoryEntry[];
  /** Newest first, capped -- see RECORD_CAP. */
  records: RecordView[];
  timings: Record<string, Timing | null>;
  events: { atMs: number; level: string; text: string }[];
  error: string | null;
}

/**
 * The board runs indefinitely and the log view is a diagnostic, not an
 * archive. Rendering an unbounded list is how a demo machine runs out of
 * memory twenty minutes in.
 */
const RECORD_CAP = 500;
const EVENT_CAP = 300;

const DB = 'matchmaking';
const STORE = 'keystore';

/** IndexedDB rather than localStorage: this holds a master secret, and
 *  localStorage is synchronous, size-limited, and trivially readable by any
 *  script that ends up on the page. Neither is a real defence, but one of them
 *  is not actively worse. */
async function idb(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB, 1);
    req.onupgradeneeded = () => req.result.createObjectStore(STORE);
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

async function store(key: string, value: string): Promise<void> {
  const db = await idb();
  await new Promise<void>((resolve, reject) => {
    const tx = db.transaction(STORE, 'readwrite');
    tx.objectStore(STORE).put(value, key);
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
  });
}

async function load(key: string): Promise<string | null> {
  const db = await idb();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(STORE, 'readonly');
    const req = tx.objectStore(STORE).get(key);
    req.onsuccess = () => resolve((req.result as string) ?? null);
    req.onerror = () => reject(req.error);
  });
}

export async function clearIdentity(): Promise<void> {
  const db = await idb();
  await new Promise<void>((resolve) => {
    const tx = db.transaction(STORE, 'readwrite');
    tx.objectStore(STORE).clear();
    tx.oncomplete = () => resolve();
  });
}

export class Client {
  private worker: Worker;
  private listeners = new Set<(s: ClientState) => void>();

  state: ClientState = {
    ready: false,
    userId: null,
    committee: null,
    sortition: null,
    hasPublishedProfile: false,
    profile: null,
    profileVersions: 0,
    profileUnchanged: 0,
    resubmitted: { seq: 0, count: 0 },
    chain: { length: 0, head_hex: '', verified: true },
    directory: [],
    records: [],
    timings: {},
    events: [],
    error: null,
  };

  constructor() {
    this.worker = new Worker(new URL('./worker.ts', import.meta.url), { type: 'module' });
    this.worker.onmessage = (ev: MessageEvent<Event>) => this.apply(ev.data);
  }

  subscribe(fn: (s: ClientState) => void): () => void {
    this.listeners.add(fn);
    fn(this.state);
    return () => this.listeners.delete(fn);
  }

  private notify() {
    this.state = { ...this.state };
    this.listeners.forEach((fn) => fn(this.state));
  }

  private apply(e: Event) {
    const s = this.state;
    switch (e.type) {
      case 'phrase':
        // Not stored in ClientState on purpose -- see revealPhrase().
        break;
      case 'ready':
        s.ready = true;
        s.userId = e.userId;
        void store('identity', e.keystoreJson);
        break;
      case 'record':
        s.records = [e.record, ...s.records].slice(0, RECORD_CAP);
        break;
      case 'chain':
        s.chain = e.status;
        break;
      case 'directory':
        s.directory = e.entries;
        break;
      case 'committee':
        s.committee = e.status;
        break;
      case 'sortition':
        s.sortition = e.status;
        break;
      case 'profile':
        s.profile = e.profile;
        break;
      case 'profileUnchanged':
        s.profileUnchanged += 1;
        break;
      case 'resubmitted':
        s.resubmitted = { seq: s.resubmitted.seq + 1, count: e.count };
        break;
      case 'onboarding':
        s.hasPublishedProfile = e.state.hasPublishedProfile;
        s.profileVersions = e.state.profileVersions;
        break;
      case 'timing':
        s.timings = { ...s.timings, [e.pairId]: e.timing };
        break;
      case 'log':
        s.events = [{ atMs: Date.now(), level: e.level, text: e.text }, ...s.events].slice(0, EVENT_CAP);
        break;
      case 'error':
        // Surfaced, not swallowed. The one error that matters most -- a chain
        // that no longer verifies -- means the board served inconsistent
        // history, and continuing as if nothing happened would be the wrong
        // thing to show a user.
        s.error = e.text;
        s.events = [{ atMs: Date.now(), level: 'error', text: e.text }, ...s.events].slice(0, EVENT_CAP);
        break;
    }
    this.notify();
  }

  private send(cmd: Command) {
    this.worker.postMessage(cmd);
  }

  /** Start up, restoring a previous identity if one is stored. */
  async start(boardUrl: string, config: BoardConfig, paillierBits: number) {
    const keystoreJson = (await load('identity')) ?? undefined;
    this.send({ type: 'init', boardUrl, config, paillierBits, keystoreJson });
  }

  /** Is there an identity on this device already? */
  static async hasIdentity(): Promise<boolean> {
    return (await load('identity')) !== null;
  }

  /**
   * Adopt an identity from its 24 words.
   *
   * Not authentication. There is no session, nothing to log out of, and a
   * phrase that does not match is not a wrong password -- it is somebody else.
   */
  async restore(phrase: string, boardUrl: string, config: BoardConfig, paillierBits: number) {
    this.send({ type: 'restore', boardUrl, config, paillierBits, phrase });
  }

  /**
   * Fetch the recovery phrase for display.
   *
   * Deliberately a request rather than a field on state: it should exist in the
   * UI only while a screen is deliberately showing it, not sit in a store that
   * every component can read and any logger can serialise.
   */
  revealPhrase(): Promise<string[]> {
    return new Promise((resolve, reject) => {
      const onMessage = (ev: MessageEvent<Event>) => {
        if (ev.data.type === 'phrase') {
          this.worker.removeEventListener('message', onMessage);
          resolve(ev.data.words);
        } else if (ev.data.type === 'error') {
          this.worker.removeEventListener('message', onMessage);
          reject(new Error(ev.data.text));
        }
      };
      this.worker.addEventListener('message', onMessage);
      this.send({ type: 'revealPhrase' });
    });
  }

  /** Keystore JSON, for a file download. Faster restore than the phrase, since
   *  it skips re-deriving the committee key -- but a file in Downloads is a
   *  convenience, not a backup. */
  async exportKeystore(): Promise<string | null> {
    return load('identity');
  }

  async importKeystore(json: string, boardUrl: string, config: BoardConfig, paillierBits: number) {
    await store('identity', json);
    this.send({ type: 'init', boardUrl, config, paillierBits, keystoreJson: json });
  }

  // There is no method here that begins committee duty, and there must never
  // be one. Privacy survives two dishonest members out of three; a device that
  // could seat itself would seat itself for the pair it wanted to read, and
  // there would be nothing left to survive. Sortition decides, and the engine
  // acts on the draw without asking this layer.

  /**
   * Publish, or update.
   *
   * There is no third case. An update is a new post that supersedes the last
   * one by convention; the board is append-only and every earlier version stays
   * where it is, readable by anybody who replays the log.
   */
  postProfile(profile: MyProfile) {
    this.send({ type: 'postProfile', profile });
  }

  /** `like: false` is an ignore. Both post; only the pair learns which. */
  decide(peerUserId: string, like: boolean) {
    this.send({ type: 'submit', peerUserId, like });
  }

  /**
   * The bytes of one record, for the inspector.
   *
   * A request rather than a field, like the recovery phrase: a megabyte of hex
   * has no business sitting in state that every component re-reads on every
   * render. Resolves to `null` when the record has aged out of the worker's
   * cache.
   */
  recordBytes(seq: number): Promise<string | null> {
    return new Promise((resolve) => {
      const onMessage = (ev: MessageEvent<Event>) => {
        if (ev.data.type !== 'recordBytes' || ev.data.seq !== seq) return;
        this.worker.removeEventListener('message', onMessage);
        resolve(ev.data.hex);
      };
      this.worker.addEventListener('message', onMessage);
      this.send({ type: 'recordBytes', seq });
    });
  }

  refresh() {
    this.send({ type: 'refresh' });
  }

}