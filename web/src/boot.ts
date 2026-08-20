/**
 * Startup, and the facts the first screen is derived from.
 *
 * The Paillier modulus is not a preference: the chain verifier sizes every
 * ciphertext field against it, so a client that guesses differently from the
 * board rejects the first record it sees and latches a broken chain. `/head`
 * reports what the board was started with, which also makes the modulus figure
 * in the committee drawer a fact rather than a caption.
 *
 * Whether an identity already exists decides whether anything starts at all:
 * calling `start()` with nothing stored generates a key and posts its
 * registration, which is precisely what somebody arriving to restore does not
 * want.
 */

import type { BoardConfig, Client } from './client';
import { assertWordlistIntact } from './worker';
import init from '../pkg/mm_wasm.js';

/** Only used if `/head` cannot be reached. */
const FALLBACK_BITS = 3072;

/**
 * How many entrants before a committee forms.
 *
 * Not a tuning knob so much as the shape of the guarantee: three seats drawn
 * from three people is not a draw. The engine defaults to twice the committee
 * size and this says the same thing out loud.
 */
const MIN_ENTRANTS = 6;

let bits = FALLBACK_BITS;
let boardLen = 0;
let config: BoardConfig = { epochGenesisMs: 0, epochDurationMs: 3_600_000, minEntrants: MIN_ENTRANTS };

/** The board's modulus, once known. */
export const paillierBits = () => bits;

/**
 * The board's epoch calendar, once known.
 *
 * Read from `/head` rather than agreed out of band, so every client draws
 * against the same boundaries. A client on its own calendar would compute a
 * committee nobody else recognises.
 */
export const boardConfig = () => config;

/**
 * How long the board's log was when this page loaded.
 *
 * The replay is what turns `hasPublishedProfile` from "not yet" into a fact, and
 * nothing in the stream says when it has finished. Comparing the verifier's own
 * length against the length the board reported at boot does say so, and that is
 * what keeps a returning user off the setup screen while their profile is still
 * in flight.
 */
export const boardLengthAtBoot = () => boardLen;

export async function bootstrap(): Promise<void> {
  const [head] = await Promise.all([boardHead(), init()]);
  // Before anything else can go wrong quietly. A truncated word list passes
  // every other check and fails only at the moment somebody tries to restore,
  // weeks later, looking like a backend fault.
  assertWordlistIntact();
  bits = head.paillierBits;
  boardLen = head.len;
  config = {
    epochGenesisMs: head.epochGenesisMs,
    epochDurationMs: head.epochDurationMs,
    minEntrants: MIN_ENTRANTS,
  };
}

/** Adopt the identity already on this device. Not called when there is none. */
export function startExisting(client: Client): void {
  void client.start(location.origin, config, bits);
}

interface Head {
  paillierBits: number;
  len: number;
  epochGenesisMs: number;
  epochDurationMs: number;
}

async function boardHead(): Promise<Head> {
  const fallback: Head = {
    paillierBits: FALLBACK_BITS,
    // Zero means "do not wait": if the board cannot say how much history there
    // is, holding a loading state forever would be worse than routing early.
    len: 0,
    epochGenesisMs: 0,
    epochDurationMs: 3_600_000,
  };
  try {
    const res = await fetch(`${location.origin}/head`);
    if (!res.ok) return fallback;
    const info = (await res.json()) as Record<string, unknown>;
    const num = (k: string, d: number) => (typeof info[k] === 'number' ? (info[k] as number) : d);
    return {
      paillierBits: num('paillier_bits', fallback.paillierBits),
      len: num('len', fallback.len),
      epochGenesisMs: num('epoch_genesis_ms', fallback.epochGenesisMs),
      epochDurationMs: num('epoch_duration_ms', fallback.epochDurationMs),
    };
  } catch {
    return fallback;
  }
}

// ------------------------------------------------------------- backup state
//
// The one onboarding fact the board cannot hold. Whether somebody copied 24
// words onto paper is not knowable from a log.
//
// Three values, not a boolean: a boolean cannot tell "hasn't got to it yet"
// apart from "decided not to", and would send anyone who deliberately skipped
// back to the phrase screen on every reload for the rest of time.

export type BackupState =
  /** Created, not yet addressed. A reload comes back to the phrase screen. */
  | 'pending'
  /** The words are demonstrably in the owner's hands. */
  | 'done'
  /** Declined on purpose. Do not ask again; the drawer keeps it reachable. */
  | 'skipped';

export interface BackupRecord {
  userId: string;
  state: BackupState;
}

// Same database and store as the keystore, so `clearIdentity()` takes this with
// it. An identity and the question of whether its phrase was written down have
// no meaning apart from each other.
const DB = 'matchmaking';
const STORE = 'keystore';
const BACKUP_KEY = 'backup';

async function idb(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB, 1);
    req.onupgradeneeded = () => {
      if (!req.result.objectStoreNames.contains(STORE)) req.result.createObjectStore(STORE);
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

export async function loadBackupState(): Promise<BackupRecord | null> {
  try {
    const db = await idb();
    const raw = await new Promise<string | null>((resolve, reject) => {
      const tx = db.transaction(STORE, 'readonly');
      const req = tx.objectStore(STORE).get(BACKUP_KEY);
      req.onsuccess = () => resolve((req.result as string) ?? null);
      req.onerror = () => reject(req.error);
    });
    if (!raw) return null;
    const rec = JSON.parse(raw) as BackupRecord;
    return rec.state === 'pending' || rec.state === 'done' || rec.state === 'skipped' ? rec : null;
  } catch {
    return null;
  }
}

export async function saveBackupState(userId: string, state: BackupState): Promise<void> {
  try {
    const db = await idb();
    await new Promise<void>((resolve, reject) => {
      const tx = db.transaction(STORE, 'readwrite');
      tx.objectStore(STORE).put(JSON.stringify({ userId, state }), BACKUP_KEY);
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error);
    });
  } catch {
    /* private mode; the phrase screen offers itself again next visit */
  }
}

// ------------------------------------------------------------- date of birth
//
// Kept on the device and nowhere else. The board gets the derived age, which is
// one of about eighty values; the date is one of some thirty thousand, and on a
// log that keeps everything forever that is the difference between something
// true about a person and something that identifies them.
//
// Same store as the keystore, so `clearIdentity()` takes it with the identity
// it belongs to. Nothing about it is published, logged, or sent anywhere.

const DOB_KEY = 'dob';

/** A date of birth, as three plain numbers. Never leaves this module's store. */
export interface Dob {
  day: number;
  month: number;
  year: number;
}

export async function loadDob(): Promise<Dob | null> {
  try {
    const db = await idb();
    const raw = await new Promise<string | null>((resolve, reject) => {
      const tx = db.transaction(STORE, 'readonly');
      const req = tx.objectStore(STORE).get(DOB_KEY);
      req.onsuccess = () => resolve((req.result as string) ?? null);
      req.onerror = () => reject(req.error);
    });
    if (!raw) return null;
    const d = JSON.parse(raw) as Dob;
    return ageOn(d) === null ? null : d;
  } catch {
    return null;
  }
}

export async function saveDob(dob: Dob): Promise<void> {
  try {
    const db = await idb();
    await new Promise<void>((resolve, reject) => {
      const tx = db.transaction(STORE, 'readwrite');
      tx.objectStore(STORE).put(JSON.stringify(dob), DOB_KEY);
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error);
    });
  } catch {
    /* private mode. The age still publishes; only the birthday check is lost. */
  }
}

/**
 * Age from a date of birth, or null if that is not a date.
 *
 * Reads the clock every time it is called, on purpose. An age is not a stored
 * number that was true once -- birthdays happen, and the published one follows.
 */
export function ageOn(d: Dob, now: Date = new Date()): number | null {
  const { day, month, year } = d;
  if (!Number.isInteger(day) || !Number.isInteger(month) || !Number.isInteger(year)) return null;
  if (month < 1 || month > 12 || day < 1 || year < 1900) return null;
  // Day zero of the next month is the last day of this one, which is how
  // February gets its own answer in a leap year without a table.
  if (day > new Date(year, month, 0).getDate()) return null;
  const born = new Date(year, month - 1, day);
  if (born > now) return null;
  const hadBirthday =
    now.getMonth() + 1 > month || (now.getMonth() + 1 === month && now.getDate() >= day);
  return now.getFullYear() - year - (hadBirthday ? 0 : 1);
}

/**
 * What to assume when there is no record, or one for a different identity.
 *
 * `pending` on purpose. Being shown the words again costs a person one click;
 * not being shown them costs them the identity, and this is the direction that
 * errs towards the first.
 */
export function backupStateFor(rec: BackupRecord | null, userId: string | null): BackupState {
  if (!rec) return 'pending';
  if (userId !== null && rec.userId !== userId) return 'pending';
  return rec.state;
}
