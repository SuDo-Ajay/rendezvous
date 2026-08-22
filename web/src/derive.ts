/**
 * Every value the screens read, in one place.
 *
 * This is `renderVals()` from the design artifact, ported. The artifact bound a
 * template to flat presentational values and so does this: the JSX under
 * `screens/`, `identity/` and `committee/` decides layout and nothing else, and
 * every colour, label and threshold lives here where the whole design can be
 * read in one pass.
 *
 * Nothing here invents data. Where the backend does not yet expose something the
 * design assumed, the value is either derived honestly from what is known or
 * left in an explicit "not known yet" state. Guessing progress from elapsed time
 * would be the one unforgivable bug in this particular app.
 */

import type { ClientState, MyProfile, Prompt, SortitionStatus, Timing } from './client';
import { ageOn, type BackupState } from './boot';
import { cropBox, outputSize, roomFor, sizeLabel, type Loaded } from './photo';
import {
  LIMITS,
  blank,
  byteLength,
  checkPhrase,
  clampBytes,
  completeWord,
  photoBytes,
  promptById,
  promptCatalogue,
  promptCategories,
  stripControl,
} from './worker';

// --------------------------------------------------------------- design props

/**
 * The knobs the design artifact exposed. They are part of the design, not of
 * the protocol, so they live here with their authored defaults.
 */
export interface DesignProps {
  logDensity: 'comfortable' | 'compact';
  confirmStyle: 'confirm' | 'hold';
  matchAccent: string;
}

export const DESIGN: DesignProps = {
  logDensity: 'comfortable',
  confirmStyle: 'confirm',
  matchAccent: '#A44A2E',
};

/** Kind names as the board spells them; the filter row is built from this. */
export const KINDS = [
  'Register',
  'Profile',
  'CommitteeKeys',
  'LikeSubmission',
  'TripleRoundA',
  'TripleRoundB',
  'MatchShare',
] as const;

// The three font stacks the artifact used, spelled out once.
export const MONO = "'IBM Plex Mono',monospace";
export const SERIF = 'Newsreader,serif';
export const SANS = "'IBM Plex Sans',system-ui,sans-serif";

export const PHRASE_WORDS = 24;

// The hatches an empty tile is filled with, and a photo sits on top of one
// rather than replacing it. Somebody with no photos is now the ordinary case
// rather than an edge one -- choosing and cropping is work in a way that
// pasting a link was not -- so the placeholder has to look like a decision the
// design made, which is what a hatch and an initial are.
export const HATCH = 'repeating-linear-gradient(135deg,#EFE9DD 0 6px,#F7F3EA 6px 12px)';
export const HATCH_45 = 'repeating-linear-gradient(45deg,#EFE9DD 0 5px,#F7F3EA 5px 10px)';
/** The editor's own tiles: same angle as the gallery, finer stripe. */
export const HATCH_FINE = 'repeating-linear-gradient(135deg,#EFE9DD 0 5px,#F7F3EA 5px 10px)';

/** The frame every published photo is cropped to, and every tile drawn at. */
export const PHOTO_ASPECT = '4/5';

// ---------------------------------------------------------------------- state

export type Nav = 'profile' | 'discover' | 'matches' | 'board';

/**
 * A profile being edited.
 *
 * No age. It is derived from a date of birth this device holds and the editor
 * does not offer it -- asked once at sign-up, shown read-only afterwards. That
 * is a rule this interface keeps rather than one the board enforces: the board
 * checks that a post is well formed, not that it agrees with an earlier one.
 */
export interface Draft {
  name: string;
  bio: string;
  photos: DraftPhoto[];
  prompts: Prompt[];
}

/**
 * A photo in an open editor.
 *
 * `url` is a `data:image/webp;base64,…` string, and it is the same string
 * whether it came back from the board or out of the encoder a moment ago --
 * which is what lets a save hand it straight on with no conversion in either
 * direction.
 */
export interface DraftPhoto {
  url: string;
  /**
   * Whether the budget pushed quality below the default on the way in.
   *
   * Known only for a photo added in this session; one read back from the board
   * is just bytes, and there is no honest way to say what quality produced it.
   * So this is never a claim about a published photo, only about what just
   * happened.
   */
  degraded: boolean;
}

/** A saved profile, opened for editing. */
export function draftFrom(p: MyProfile | null): Draft {
  return {
    name: p?.displayName ?? '',
    bio: p?.bio ?? '',
    photos: p ? p.photos.map((url) => ({ url, degraded: false })) : [],
    prompts: p ? p.prompts.map((q) => ({ ...q })) : [],
  };
}

/**
 * Whether two profiles are the same one.
 *
 * Field by field rather than by serialising: this decides whether a save is a
 * no-op, and a key-order difference between a locally built profile and one
 * read back off the board would turn "nothing to publish" into a post that
 * appends nothing and a drawer that waits for it forever.
 */
export function sameProfile(a: MyProfile | null, b: MyProfile | null): boolean {
  if (!a || !b) return a === b;
  return (
    a.displayName === b.displayName &&
    a.bio === b.bio &&
    a.age === b.age &&
    a.photos.length === b.photos.length &&
    a.photos.every((u, i) => u === b.photos[i]) &&
    a.prompts.length === b.prompts.length &&
    a.prompts.every((q, i) => q.id === b.prompts[i].id && q.answer === b.prompts[i].answer)
  );
}

/**
 * A draft, as the engine would take it.
 *
 * Empty rows are dropped rather than sent: a prompt with no answer is refused,
 * and a form that lets you add a row and then fails on save because you left it
 * blank would be a trap. Leaving a row out is not a deletion of anything --
 * nothing was ever published.
 */
export function profileFrom(d: Draft, age: number): MyProfile {
  return {
    displayName: d.name.trim(),
    bio: d.bio,
    // Passed in rather than read off the draft: the age belongs to the date of
    // birth on this device, and the only caller entitled to supply it is the one
    // that has read it.
    age,
    // Untouched. These are the encoder's own output or the board's own answer,
    // and there is nothing in a data URL that trimming or filtering could
    // usefully do to it.
    photos: d.photos.map((ph) => ph.url),
    // Resolved here so this is the same shape the engine reports back, which is
    // what lets a save be compared against what the board ended up holding. A
    // prompt outside the catalogue is dropped, exactly as the engine drops it.
    prompts: d.prompts.flatMap((q) => {
      const def = blank(q.answer) ? null : promptById(q.id);
      return def
        ? [{ id: q.id, question: def.text, category: def.category, answer: q.answer.trim() }]
        : [];
    }),
  };
}

/**
 * Where the app is, derived rather than remembered.
 *
 * `gate` / `phrase` / `setup` / `app` are not steps in a sequence -- they are
 * what three facts happen to say right now: whether an identity exists, what its
 * backup state is, and whether the board holds a profile from it. Reload at any
 * point and the same three facts put you back in the same place, because there
 * is no position to lose.
 *
 * `loading` is the honest answer while a fact is still arriving.
 */
export type Base = 'loading' | 'gate' | 'phrase' | 'setup' | 'app';

/**
 * A position *within* a base, and the only thing a reload is allowed to forget.
 *
 * `verify` is a step inside backup, not past it, so a reload returns to the
 * phrase. `restore` is a detour from the gate, so a reload returns to the gate.
 */
export type Step = null | 'restore' | 'verify';

export type Screen = Base | 'restore' | 'verify';

/**
 * The whole of the routing, as a function of facts.
 *
 * Exported because the decision to begin committee duty depends on the same
 * answer: key generation holds the worker for tens of seconds, and doing that
 * while somebody is waiting on their phrase or their first profile post would
 * stall the only two round trips first run needs.
 */
export function baseScreen(f: {
  hasIdentity: boolean;
  ready: boolean;
  backup: BackupState;
  caughtUp: boolean;
  hasPublishedProfile: boolean;
}): Base {
  if (!f.hasIdentity) return 'gate';
  if (!f.ready) return 'loading';
  // A local fact, and the first question in the flow: no need to wait on the
  // board to answer it.
  if (f.backup === 'pending') return 'phrase';
  if (!f.caughtUp) return 'loading';
  return f.hasPublishedProfile ? 'app' : 'setup';
}

/** Local interface state. None of it is protocol, none of it is the phrase. */
export interface UiState {
  step: Step;
  nav: Nav;
  confirm: { uid: string; like: boolean } | null;
  hold: { uid: string; like: boolean } | null;
  open: Record<string, boolean>;
  filters: string[];
  traceOn: boolean;
  /**
   * The peer of the last decision made on this device. The pair id is looked up
   * from the directory rather than stored, so trace follows the same pairing the
   * engine uses. Forgotten on reload, which is why the button hides itself.
   */
  traceUid: string | null;
  drawer: boolean;
  notice: boolean;
  pName: string;
  pBio: string;
  /** Date of birth, as typed. Three fields, because a date is three answers. */
  dobD: string;
  dobM: string;
  dobY: string;
  /** Whether the date has been left once, so nothing is criticised mid-typing. */
  dobTouched: boolean;
  /**
   * The person Discover is showing.
   *
   * Set when a decision is made, so the card stays put long enough to say what
   * happened rather than the queue jumping out from under the tap. Cleared by
   * "Next person", which is what advances.
   */
  currentId: string | null;
  /** The board record open in the inspector, by sequence. */
  recSeq: number | null;
  // --- profile editing
  /** The open editor's working copy, or null when nothing is being edited. */
  edit: Draft | null;
  editOpen: boolean;
  pickOpen: boolean;
  pickCat: string;
  /** A file is being dragged over the picker. Purely how the dashed box looks. */
  dragOver: boolean;
  /** A file is being read, or a crop encoded. Both take a visible moment. */
  photoBusy: boolean;
  /**
   * Why the last photo did not go in, in the terms the refusal was about.
   *
   * Always about size or about the file, never about the person: adding a sixth
   * photo is not a mistake, and the only reason anything is refused here is that
   * the megabyte has genuinely run out.
   */
  photoMsg: string;
  /**
   * What the board did with the last save, once it has said.
   *
   * `'unchanged'` is not a failure: it means the board already held that exact
   * profile from an earlier post, so it appended nothing and the newest version
   * is still whatever it was.
   */
  saved: null | 'updated' | 'unchanged';
  /**
   * How many decisions the last re-send announcement covered. Zero shows
   * nothing.
   *
   * Held here rather than read from the client state because it is a passing
   * announcement, not a fact about the board: it goes away on a timer, and the
   * re-send it describes stays done.
   */
  resent: number;
  // --- identity, backup, restore
  /** Which three positions the verify step asks for. Chosen once per phrase. */
  vSlots: number[];
  vIn: string[];
  /** The 24 boxes on the restore screen. Never a phrase we issued. */
  rw: string[];
  rwFocus: number | null;
  copied: boolean;
  exported: boolean;
  settings: boolean;
  reveal: boolean;
  resetArmed: boolean;
  importMsg: string;
  /** A restore that the backend refused, shown against the phrase itself. */
  restoreMsg: string;
}

export const INITIAL_UI: UiState = {
  step: null,
  nav: 'discover',
  confirm: null,
  hold: null,
  open: {},
  filters: [],
  traceOn: false,
  traceUid: null,
  drawer: false,
  notice: false,
  pName: '',
  pBio: '',
  dobD: '',
  dobM: '',
  dobY: '',
  dobTouched: false,
  currentId: null,
  recSeq: null,
  edit: null,
  editOpen: false,
  pickOpen: false,
  dragOver: false,
  photoBusy: false,
  photoMsg: '',
  // Empty rather than the first category: this constant is evaluated before the
  // wasm is initialised, and the catalogue lives in the wasm. `derive` fills it
  // in at render, by which time the engine is up.
  pickCat: '',
  saved: null,
  resent: 0,
  vSlots: [],
  vIn: ['', '', ''],
  rw: new Array(PHRASE_WORDS).fill(''),
  rwFocus: null,
  copied: false,
  exported: false,
  settings: false,
  reveal: false,
  resetArmed: false,
  importMsg: '',
  restoreMsg: '',
};

/**
 * The photo being cropped, if one is.
 *
 * Held apart from `UiState` because it carries a decoded `HTMLImageElement`,
 * and everything in `UiState` is plain data that a reload is free to forget.
 * This is the same reason the recovery phrase is held apart: not secrecy here,
 * just that it is not the same kind of thing.
 */
export interface CropSession extends Loaded {
  zoom: number;
  ox: number;
  oy: number;
}

export interface DeriveState {
  client: ClientState;
  ui: UiState;
  /** An open cropper, or null. */
  crop: CropSession | null;
  /** Seconds since key generation started. Only read while keys are pending. */
  kgElapsed: number;
  /** The board's Paillier modulus, from `/head`. Null until it answers. */
  modulusBits: number | null;
  /** seq -> when this device first saw it, for the row-arrival animation. */
  arrivals: Map<number, number>;
  /** True once an identity exists on this device. */
  hasIdentity: boolean;
  /**
   * The board's replay has reached at least the length it reported at boot.
   *
   * `hasPublishedProfile` is false until our own profile post comes back, and
   * false-because-not-yet is indistinguishable from false-because-never. This is
   * what tells the two apart.
   */
  caughtUp: boolean;
  /** Whether this identity's phrase has been addressed, and how. */
  backup: BackupState;
  /**
   * The 24 words, present only while a screen is deliberately showing them.
   *
   * Deliberately not part of `UiState` and never in `ClientState`: it is fetched
   * on request, held for exactly as long as it is on screen, and dropped. There
   * is nowhere for a logger to find it.
   */
  words: string[] | null;
  /** A phrase or keystore was adopted this session; the key share is a rebuild. */
  restored: boolean;
  /**
   * The hex of the record the inspector is showing, once it has arrived.
   *
   * Fetched on open and dropped on close, like the recovery phrase: a megabyte
   * of hex has no business living in state that every render walks past.
   */
  recHex: string | null;
  /** A restore is in flight: submitted, and `ready` has not come back. */
  restorePending: boolean;
}

export interface Actions {
  setNav(nav: Nav): void;
  ask(uid: string, like: boolean): void;
  cancel(): void;
  startHold(uid: string, like: boolean): void;
  holdEnd(): void;
  decide(uid: string, like: boolean): void;
  toggleFilter(kind: string): void;
  clearFilters(): void;
  toggleTrace(): void;
  toggleOpen(pair: string): void;
  openDuty(): void;
  closeDuty(): void;
  dismissNotice(e: { stopPropagation(): void }): void;
  openDutyFromNotice(e: { stopPropagation(): void }): void;
  setName(v: string): void;
  setBio(v: string): void;
  publish(): void;
  // --- profile editing
  openEdit(): void;
  closeEdit(): void;
  setEdit(patch: Partial<Draft>): void;
  dropPhoto(i: number): void;
  movePhoto(i: number, by: -1 | 1): void;
  // --- the picker
  /** A file chosen or dropped. Opens the cropper; nothing is added yet. */
  chooseFile(file: File | null): void;
  setDragOver(on: boolean): void;
  setCrop(part: 'zoom' | 'ox' | 'oy', value: number): void;
  cancelCrop(): void;
  commitCrop(): void;
  openPick(): void;
  closePick(): void;
  setPickCat(cat: string): void;
  addPrompt(id: number): void;
  setAnswer(i: number, answer: string): void;
  dropPrompt(i: number): void;
  saveProfile(): void;
  nextPerson(): void;
  openRecord(seq: number): void;
  closeRecord(): void;
  setDob(part: 'D' | 'M' | 'Y', value: string): void;
  touchDob(): void;
  reset(): void;
  // --- identity, backup, restore
  createIdentity(): void;
  goRestore(): void;
  backToGate(): void;
  backToPhrase(): void;
  toVerify(): void;
  /** Fetch the words when the phrase screen has rendered without them. */
  requestPhrase(): void;
  skipBackup(): void;
  markBackedUp(): void;
  copyPhrase(): void;
  onVerify(slot: number, value: string): void;
  onWord(i: number, value: string): void;
  focusWord(i: number): void;
  blurWord(i: number): void;
  pickWord(i: number, word: string): void;
  onWordKey(i: number, e: { key: string; preventDefault(): void }): void;
  onPasteWords(e: { clipboardData: DataTransfer | null; preventDefault(): void }): void;
  doRestore(): void;
  onImportFile(file: File | null): void;
  openSettings(): void;
  closeSettings(): void;
  doReveal(): void;
  doHide(): void;
  exportKeystore(): void;
  armReset(): void;
  cancelReset(): void;
  doReset(): void;
}

// ------------------------------------------------------------------- helpers

export type Phase = 'awaiting' | 'resolving' | 'done';

export function phaseFor(t: Timing | null | undefined): Phase {
  if (!t) return 'awaiting';
  if (t.shares_seen === 3) return 'done';
  // Only true once both decisions are on the board. Never inferred from how
  // long the wait has been.
  return t.second_submission_us != null ? 'resolving' : 'awaiting';
}

export function short(h: string | null | undefined): string {
  return h ? h.slice(0, 8) + '…' + h.slice(-6) : '—';
}

export function clock(ms: number): string {
  const d = new Date(ms);
  const p = (n: number, l: number) => ('000' + n).slice(-l);
  return (
    p(d.getHours(), 2) +
    ':' +
    p(d.getMinutes(), 2) +
    ':' +
    p(d.getSeconds(), 2) +
    '.' +
    p(d.getMilliseconds(), 3)
  );
}

export function kindColor(k: string): string {
  if (k === 'LikeSubmission') return '#4FBFA8';
  if (k === 'TripleRoundA' || k === 'TripleRoundB') return '#8B93D6';
  if (k === 'MatchShare') return '#E08258';
  return '#8E877B';
}

/**
 * Autocomplete for one box, from the real 2048-word list in the engine.
 *
 * An exact match is dropped so the menu closes once a word is complete, and the
 * list is trimmed to five because the box is a quarter of a column wide. The
 * list is alphabetical, so a word is itself the first candidate for its own
 * prefix -- which is what `isWord` below relies on.
 */
export function candidates(prefix: string): string[] {
  if (!prefix) return [];
  return completeWord(prefix)
    .filter((w) => w !== prefix)
    .slice(0, 5);
}

export function isWord(w: string): boolean {
  return !!w && completeWord(w)[0] === w;
}

// -------------------------------------------------------------------- derive

export function derive(s: DeriveState, props: DesignProps, act: Actions) {
  const cs = s.client;
  const accent = props.matchAccent;
  const dense = props.logDensity === 'compact';
  const holdMode = props.confirmStyle === 'hold';

  // Three facts, in the order they become knowable. Nothing here is a position
  // in a sequence, so there is nothing for a reload to lose.
  const base = baseScreen({
    hasIdentity: s.hasIdentity,
    ready: cs.ready,
    backup: s.backup,
    caughtUp: s.caughtUp,
    hasPublishedProfile: cs.hasPublishedProfile,
  });

  const screen: Screen =
    base === 'gate' && s.ui.step === 'restore'
      ? 'restore'
      : base === 'phrase' && s.ui.step === 'verify'
        ? 'verify'
        : base;

  const inApp = screen === 'app';

  // Committee duty. `committee` is present from the moment the draw seats this
  // device, with `keys_ready: false` through the tens of seconds it takes to
  // build the key share.
  const c = cs.committee;
  const draw: SortitionStatus | null = cs.sortition;
  /**
   * Serving, according to the draw as well as to the engine.
   *
   * The engine is told it has a seat before it can prove it, so the interface
   * can describe the wait -- and there is no way to tell it otherwise if the
   * seat then turns out not to be held. The draw is the authority on who sits
   * this epoch, so a claim it does not corroborate is not shown. Without this,
   * a device whose seat moved under a key search would keep announcing duty it
   * does not have until the epoch ended.
   */
  const serving = !!c && (!draw || draw.seat !== null);
  const memberIndex = c ? c.member_index : 0;
  const keysReady = !!c && c.keys_ready;
  const rosterSize = c ? c.roster_size : 0;
  const rosterReady = !!c && c.roster_ready;
  const pairsServed = c ? c.pairs_served : 0;
  const pairsCompleted = c ? c.pairs_completed : 0;
  const epoch = c ? c.epoch : (draw?.epoch ?? 0);

  // Without a committee there is nothing to seal a decision to. On a small
  // board that is the ordinary state and not a fault, so the controls are
  // withheld rather than offered and then failing.
  const canDecide = draw ? draw.decisions_available : false;
  const minEntrants = draw?.min_entrants ?? 0;
  const tooLate = draw?.entrants_too_late ?? 0;
  const drawnCommittee = !!draw && draw.committee_formed;

  // ------------------------------------------------------- two epochs at once
  //
  // The draw runs an epoch ahead, so there are always two true things and both
  // are ordinary: a committee is serving, and the next one is being drawn. They
  // are not alternatives and they cannot share a verdict -- a board can be
  // answering decisions perfectly well now and two people short for next epoch,
  // which is the one state worth acting on and the one a single line cannot
  // say.
  const nextEpochNo = draw?.next_epoch ?? epoch + 1;
  const nextEntrants = draw?.next_entrants ?? 0;
  const nextFormed = !!draw && draw.next_committee_formed;
  const nextSeat = draw?.next_seat ?? null;
  /** Drawn for next epoch, and not yet serving it. The key share is being made. */
  const drawnNext = nextSeat !== null;

  // The shortfall, not the headcount. "1 of 6 people needed" reads as though one
  // person is needed; what somebody wants to know is how many more.
  const missing = Math.max(0, minEntrants - nextEntrants);
  const shortfall = `${missing} more ${missing === 1 ? 'person' : 'people'} needed`;

  /**
   * What the epoch now running has, which is settled and cannot change.
   *
   *  open      three members are up and decisions go out.
   *  starting  a committee was drawn for this epoch and its announcements are
   *            still landing. Seconds, now that shares are derived in advance.
   *  none      no committee serves this epoch. Nothing can be done about it
   *            from inside the epoch -- the draw for it closed at the boundary.
   */
  const nowCase: 'open' | 'starting' | 'none' | 'unknown' = !draw
    ? 'unknown'
    : canDecide
      ? 'open'
      : drawnCommittee
        ? 'starting'
        : 'none';

  /**
   * The draw that is actually open, which is the one for next epoch.
   *
   * `drawn` comes from `next_committee_formed` and never from the arithmetic.
   * The count is every ticket; the draw then discards anyone who registered
   * after it opened, so enough tickets can still produce no committee. That is
   * the third case, and without it the head would read "0 more people needed"
   * beside a draw that has produced nothing -- which is precisely the kind of
   * sentence this surface exists to avoid. A fresh board spends its whole first
   * epoch in it.
   */
  const nextCase: 'drawn' | 'short' | 'ineligible' | 'unknown' = !draw
    ? // Nothing has been said about the draw yet. Every count below would be a
      // zero standing in for an answer, and zero entrants with a zero shortfall
      // reads as a diagnosis -- "the people are there but none of them count" --
      // about a draw this device has not looked at.
      'unknown'
    : nextFormed
      ? 'drawn'
      : missing > 0
        ? 'short'
        : 'ineligible';

  const nav = (
    [
      { k: 'profile' as const, label: 'Your profile', badge: '' },
      {
        k: 'discover' as const,
        label: 'Discover',
        badge: String(cs.directory.filter((d) => d.state === 'undecided' && d.reachable).length),
      },
      {
        k: 'matches' as const,
        label: 'Matches',
        badge: String(cs.directory.filter((d) => d.state === 'matched').length),
      },
      { k: 'board' as const, label: 'Bulletin board', badge: String(cs.chain.length) },
    ]
  ).map((n) => ({
    key: n.k,
    label: n.label,
    badge: n.badge,
    bg: s.ui.nav === n.k ? '#FFFDF9' : 'transparent',
    fg: s.ui.nav === n.k ? '#221F1B' : '#6B6459',
    badgeFg: s.ui.nav === n.k ? '#8B8375' : '#A79E8E',
    go: () => act.setNav(n.k),
  }));

  /**
   * A gallery tile, 4:5, which is the frame every photo was cropped to.
   *
   * The image sits on the hatch rather than replacing it, so a tile that has
   * nothing to show is the placeholder the design already drew rather than a
   * hole. The key is the index: the url is a data URL a hundred thousand
   * characters long, and hashing that on every render to key six tiles would be
   * work spent on nothing.
   */
  const photoTiles = (urls: string[]) =>
    urls.slice(0, LIMITS.photos).map((url, i) => ({
      key: i,
      n: 'PHOTO ' + (i + 1),
      url,
      has: !!url,
      none: !url,
    }));

  /**
   * An answered prompt, with its question looked up.
   *
   * A prompt id this build does not know is dropped rather than shown blank --
   * the same rule the engine applies to everybody else's profiles. Ids are
   * append-only, so it only happens to a client older than the profile.
   */
  const promptCards = (prompts: Prompt[]) =>
    prompts.slice(0, LIMITS.prompts).flatMap((pr) => {
      const def = promptById(pr.id);
      return def ? [{ key: pr.id, q: def.text, cat: def.category, a: pr.answer }] : [];
    });

  /**
   * The circle by a name: the first photo, else the initial on a hatch.
   *
   * There is no separate avatar. A second field would be a second image on a
   * log every device replays, to say what the first photo already says, and
   * nobody keeping their gallery in order would want to keep two things in
   * order.
   */
  const thumb = (photos: string[], name: string) => {
    const url = photos[0] || '';
    return {
      initial: (name || '?').slice(0, 1).toUpperCase(),
      avatarUrl: url,
      hasAvatar: !!url,
      // The letter would sit on top of the photo otherwise.
      noAvatar: !url,
    };
  };

  const chipFor = (st: string, reachable: boolean) => {
    if (!reachable)
      return { chipLabel: 'NO KEYS', chipFg: '#A79E8E', chipBg: 'transparent', chipLine: '#E1DACD' };
    if (st === 'submitted')
      return { chipLabel: 'DECISION POSTED', chipFg: '#5C5548', chipBg: '#F2EDE3', chipLine: '#E1DACD' };
    if (st === 'matched')
      return { chipLabel: 'MATCH', chipFg: accent, chipBg: 'rgba(164,74,46,.07)', chipLine: accent };
    if (st === 'no_match')
      return { chipLabel: 'NO MATCH', chipFg: '#8B8375', chipBg: 'transparent', chipLine: '#E1DACD' };
    if (st === 'error')
      return { chipLabel: 'ERROR', chipFg: '#B3251C', chipBg: 'rgba(179,37,28,.06)', chipLine: '#B3251C' };
    return { chipLabel: 'UNDECIDED', chipFg: '#6B6459', chipBg: 'transparent', chipLine: '#D9D2C5' };
  };

  /**
   * Who Discover shows: one person, and who is left after them.
   *
   * A decision is final, so the queue is everybody still undecided and nobody
   * else. The one exception is whoever was just decided about -- pinned so the
   * card can say what happened instead of the queue jumping out from under the
   * tap -- and "Next person" is what releases it.
   */
  const pool = cs.directory.filter((p) => p.state === 'undecided');
  const pinned = s.ui.currentId
    ? (cs.directory.find((p) => p.user_id === s.ui.currentId) ?? null)
    : null;
  const visible = pinned ? [pinned] : pool.slice(0, 1);
  // The pinned person is only still in the pool while their decision has not
  // been made, which is the moment between opening the card and confirming.
  const remaining = pool.length - (pinned && pinned.state === 'undecided' ? 1 : 0);

  const people = visible.map((p) => {
    const t = (p.pair_id ? cs.timings[p.pair_id] : null) ?? null;
    // Rule: `state` only becomes matched once the engine has all three shares,
    // so there is no path here that shows an answer early.
    const ph = p.pair_id ? phaseFor(t) : null;
    const seen = t ? t.shares_seen : 0;
    const confirming = !!s.ui.confirm && s.ui.confirm.uid === p.user_id;
    const held = !!s.ui.hold && s.ui.hold.uid === p.user_id;
    const cards = promptCards(p.prompts);
    return {
      ...p,
      ...chipFor(p.state, p.reachable),
      ...thumb(p.photos, p.display_name),
      ageLabel: p.age ? String(p.age) : '',
      bioLabel: p.bio || 'No bio.',
      photos: photoTiles(p.photos),
      hasPhotos: p.photos.length > 0,
      prompts: cards,
      hasPrompts: cards.length > 0,
      // Like and pass are the same control, the same size, the same path.
      // Nothing below distinguishes them except the word.
      showTap: p.state === 'undecided' && p.reachable && canDecide && !holdMode && !confirming,
      showHold: p.state === 'undecided' && p.reachable && canDecide && holdMode && !confirming,
      showConfirm: confirming,
      confirmWord: confirming ? (s.ui.confirm!.like ? 'like' : 'pass') : '',
      isSubmitted: p.state === 'submitted',
      isMatched: p.state === 'matched',
      isNoMatch: p.state === 'no_match',
      isUnreachable: !p.reachable,
      // Not an error, and not this person's fault or ours. There is simply
      // nobody drawn to compute over the answer yet, so the controls are drawn
      // in outline rather than offered and then failing.
      showClosed: p.state === 'undecided' && p.reachable && !canDecide,
      likeFill: held && s.ui.hold!.like ? '100%' : '0%',
      passFill: held && !s.ui.hold!.like ? '100%' : '0%',
      phaseLabel: ph === 'resolving' ? 'Committee is computing' : 'Waiting for the second decision',
      phaseSub:
        ph === 'resolving'
          ? 'Shares arrive from three devices. Nothing is shown until all three are in.'
          : 'Your answer is on the board as ciphertext. It stays unreadable until both sides have posted.',
      shareDots: [0, 1, 2].map((i) => ({ bg: i < seen ? '#1F6F63' : '#DED7CA' })),
      protoLabel: t && t.protocol_us ? (t.protocol_us / 1000).toFixed(1) + ' ms' : '—',
      askLike: () => act.ask(p.user_id, true),
      askPass: () => act.ask(p.user_id, false),
      holdLike: () => act.startHold(p.user_id, true),
      holdPass: () => act.startHold(p.user_id, false),
      commit: () => {
        if (s.ui.confirm) act.decide(p.user_id, s.ui.confirm.like);
      },
      cancel: act.cancel,
    };
  });

  const matches = cs.directory
    .filter((d) => d.state === 'matched')
    .map((p) => {
      const t: Partial<Timing> = (p.pair_id ? cs.timings[p.pair_id] : null) ?? {};
      // A pair rebuilt from the board after a reload is a real match with no
      // measurement behind it: nothing on this device was running when it
      // resolved. Rendering the missing number as 0.0 ms would be inventing the
      // one figure this screen exists to report.
      const measured = t.protocol_us != null;
      const proto = t.protocol_us || 0;
      const total = t.total_us || 1;
      // A reconnect inside the measured window means the number includes a
      // network stall. Say so rather than showing it clean.
      const dirty = (t.reconnects || 0) > 0;
      const pp = Math.max(2, Math.round((proto / total) * 100));
      const fmt = (v: number) =>
        v >= 1000000 ? (v / 1000000).toFixed(1) + ' s' : (v / 1000).toFixed(1) + ' ms';
      const cards = promptCards(p.prompts);
      return {
        ...p,
        ...thumb(p.photos, p.display_name),
        ageLabel: p.age ? String(p.age) : '',
        bioLabel: p.bio || 'No bio.',
        photos: photoTiles(p.photos),
        hasPhotos: p.photos.length > 0,
        prompts: cards,
        hasPrompts: cards.length > 0,
        pairShort: short(p.pair_id),
        measured,
        protoNum: measured ? (dirty ? '≈' : '') + (proto / 1000).toFixed(1) : '—',
        heroFg: measured && !dirty ? accent : '#A79E8E',
        dirty: dirty && measured,
        reconnects: t.reconnects || 0,
        totalLabel: fmt(total),
        waitLabel: fmt(total - proto),
        protoPct: pp + '%',
        waitPct: 100 - pp + '%',
        open: !!(p.pair_id && s.ui.open[p.pair_id]),
        toggle: () => {
          if (p.pair_id) act.toggleOpen(p.pair_id);
        },
        toggleLabel: (p.pair_id && s.ui.open[p.pair_id] ? '▾' : '▸') + '  BREAKDOWN',
        breakdown: [
          { k: 'PREPARE', v: (t.prepare_us || 0) + ' µs' },
          { k: 'FIRST SHARE', v: ((t.first_share_us || 0) / 1000).toFixed(1) + ' ms' },
          { k: 'STRAGGLER', v: ((t.straggler_us || 0) / 1000).toFixed(1) + ' ms' },
          { k: 'SHARES SEEN', v: (t.shares_seen || 0) + ' of 3' },
          { k: 'RECONNECTS', v: String(t.reconnects || 0) },
          { k: 'TOTAL', v: fmt(total) },
        ],
      };
    });

  // The board screen joins nothing against the directory. This is the one lookup
  // that touches both, and it goes the safe way round -- our own peer's id to our
  // own pair id -- to filter rows. No field of the entry is rendered there.
  const tracePair = s.ui.traceUid
    ? (cs.directory.find((d) => d.user_id === s.ui.traceUid)?.pair_id ?? null)
    : null;

  const active = s.ui.filters;
  const filtered = active.length ? cs.records.filter((r) => active.indexOf(r.kind) >= 0) : cs.records;
  const traced = s.ui.traceOn && tracePair ? filtered.filter((r) => r.pair_id_hex === tracePair) : filtered;
  const now = Date.now();
  const rows = traced.slice(0, 140).map((r) => {
    const at = s.arrivals.get(r.seq);
    return {
      key: r.seq,
      seqLabel: String(r.seq),
      timeLabel: clock(r.posted_at_ms),
      kind: r.kind,
      kindColor: kindColor(r.kind),
      authorShort: short(r.author_hex),
      pairShort: r.pair_id_hex ? short(r.pair_id_hex) : '—',
      bytesLabel: r.bytes + ' B',
      op: r.fresh ? '1' : '.55',
      anim: at !== undefined && now - at < 1200 ? 'rowIn 1.1s ease-out' : 'none',
      trace: s.ui.traceOn && r.pair_id_hex === tracePair ? 'inset 2px 0 0 #4FBFA8' : 'none',
      rowBg: s.ui.recSeq === r.seq ? 'rgba(237,231,219,.07)' : 'transparent',
      open: () => act.openRecord(r.seq),
    };
  });

  // The record open in the inspector. Read from `cs.records` rather than from
  // `rows`, so a filter or a trace narrowing the list underneath cannot close
  // something already open.
  const openRec = s.ui.recSeq === null ? null : (cs.records.find((r) => r.seq === s.ui.recSeq) ?? null);

  const filterChips = [{ k: null as string | null, label: 'ALL' }]
    .concat(KINDS.map((k) => ({ k: k as string | null, label: k.toUpperCase() })))
    .map((f) => {
      const on = f.k === null ? active.length === 0 : active.indexOf(f.k) >= 0;
      const k = f.k;
      return {
        key: f.label,
        label: f.label,
        bg: on ? 'rgba(237,231,219,.10)' : 'transparent',
        fg: on ? '#EDE7DB' : '#7C7568',
        line: on ? '#5A554C' : '#2C2A26',
        toggle: k === null ? () => act.clearFilters() : () => act.toggleFilter(k),
      };
    });

  const head = cs.chain.head_hex || '';
  const fingerprint: { c: string }[] = [];
  for (let i = 0; i < 16; i++) {
    const v = parseInt(head.slice(i * 4, i * 4 + 2) || '00', 16) / 255;
    fingerprint.push({
      c: cs.chain.verified
        ? 'oklch(' + (0.3 + v * 0.46).toFixed(3) + ' 0.09 168)'
        : 'oklch(' + (0.3 + v * 0.4).toFixed(3) + ' 0.13 25)',
    });
  }

  // The four stages are what key generation genuinely does, and the worker does
  // not report which one it is on. So they render as one indeterminate working
  // state rather than four that tick over on a timer: a progress bar driven by
  // `setTimeout` in this app would be a lie about the one thing it is here to
  // demonstrate. The CANDIDATES tile is dropped for the same reason.
  // TODO: give each stage its own state once the worker reports progress --
  // 'done' / 'run' / 'wait', as the design artifact had it.
  const kgStages = [
    'Gathering entropy',
    'Searching for prime p',
    'Searching for prime q',
    'Deriving public parameters',
  ].map((label) => ({
    key: label,
    label,
    mark: '',
    dotBg: 'transparent',
    line: '#C8843A',
    anim: 'softpulse 1.4s ease-in-out infinite',
    fg: '#3E3930',
    right: '',
  }));

  const slots = [0, 1, 2].map((i) => {
    const mine = serving && memberIndex === i;
    const filled = i < rosterSize;
    return {
      // Three slots, and not one of them carries a name. A member cannot
      // identify the other two any more than it can the pairs it serves.
      // `i` is the seat as the engine spells it, kept 0-based and used only as
      // a key; `n` is the same seat counted the way a person counts.
      i: String(i),
      n: String(i + 1),
      label: mine ? 'This device' : filled ? 'Online' : 'Waiting',
      sub: mine ? 'one of three key shares' : filled ? 'key share published' : 'no keys yet',
      bg: mine ? '#F2EDE3' : filled ? '#FFFDF9' : 'transparent',
      line: mine ? '#221F1B' : filled ? '#E1DACD' : '#DED7CA',
      fg: filled ? '#221F1B' : '#A79E8E',
      dim: filled ? '#8B8375' : '#B8B0A0',
    };
  });

  const roundChip = (label: string, done: boolean, running: boolean) => ({
    label,
    bg: done ? 'rgba(31,111,99,.09)' : running ? '#F2EDE3' : 'transparent',
    line: done ? '#1F6F63' : '#E1DACD',
    fg: done ? '#1F6F63' : running ? '#6B6459' : '#B8B0A0',
  });

  // A truncated pair id and three round chips. That really is everything this
  // device knows about the work it is doing.
  const servingPairs = (c?.pairs ?? []).map((p) => ({
    key: p.pair_id_hex,
    short: short(p.pair_id_hex),
    rounds: [
      roundChip('A', p.stage >= 1, p.stage === 0),
      roundChip('B', p.stage >= 2, p.stage === 1),
      roundChip('SHARE', p.stage >= 3, p.stage === 2),
    ],
  }));

  const committeeFormed = draw ? draw.committee_formed : false;
  const dutyPipLabel = serving
    ? keysReady
      ? rosterReady
        ? 'SERVING'
        : 'ROSTER'
      : s.restored
        ? 'DERIVING'
        : 'PREPARING'
    : // Drawn for next epoch and building the share for it. Not serving, but
      // not idle either, and the pip is the one place that fits without
      // costing the card any height.
      drawnNext
      ? 'PREPARING'
      : committeeFormed
        ? 'NOT DRAWN'
        : 'NO DRAW';

  // ----------------------------------------------------- identity and backup

  const words = s.words ?? [];
  const phraseCells = words.map((w, i) => ({ key: i, n: String(i + 1), w }));

  const vFields = s.ui.vSlots.map((pos, k) => {
    const typed = s.ui.vIn[k] || '';
    const good = typed !== '' && typed === words[pos];
    return {
      key: pos,
      label: 'WORD ' + (pos + 1),
      val: typed,
      mark: good ? '✓' : '',
      line: good ? '#1F6F63' : typed ? '#C8843A' : '#D9D2C5',
      onIn: (v: string) => act.onVerify(k, v),
    };
  });
  // Entirely local. Three words read back off the paper, compared against the
  // list already on this screen -- it never goes near the backend, and getting
  // it wrong does nothing except refuse to advance.
  const vDone =
    words.length === PHRASE_WORDS &&
    s.ui.vSlots.length === 3 &&
    s.ui.vSlots.every((pos, k) => s.ui.vIn[k] === words[pos]);

  const rwFilledCount = s.ui.rw.filter(Boolean).length;
  const complete = rwFilledCount === PHRASE_WORDS;
  // Only ask the engine once every box has something in it; a partial phrase
  // fails on word count, which is not what a half-typed phrase means.
  const check = complete ? checkPhrase(s.ui.rw.join(' ')) : null;
  const badIndex = check && !check.ok && check.word_index != null ? check.word_index : null;

  // Four failures that mean different things, kept apart, because the right
  // response to each is different.
  const phraseMsg = (): string => {
    if (!check || check.ok) return '';
    switch (check.kind) {
      case 'unknown_word':
        // One word to fix, and it is underlined where it sits.
        return badIndex !== null
          ? '“' + s.ui.rw[badIndex] + '” is not one of the 2048 words.'
          : 'One of these is not a word from the list.';
      case 'word_count':
        return 'That does not look like a 24-word phrase.';
      case 'truncated_wordlist':
        // Not this person's problem and not fixable by retyping: the software
        // that produced the phrase was using a cut-down word list. Saying
        // "invalid phrase" here would send somebody hunting a typo that is not
        // there.
        return 'These words came from a build with an incomplete word list. That is a bug in whatever produced them, not something retyping can fix.';
      default:
        // Every word is real and the phrase still does not check out. There is
        // no single word to blame, and guessing at one would send somebody to
        // correct a word that was right.
        return 'All 24 are real words, but they do not check out together. One word is wrong, or two are out of order.';
    }
  };
  const rwMsg = s.ui.restoreMsg || phraseMsg();

  const rwWords = s.ui.rw.map((w, i) => {
    const known = isWord(w);
    const bad = complete && s.ui.rwFocus !== i && badIndex === i;
    const cands = candidates(w);
    return {
      key: i,
      n: String(i + 1),
      id: 'rw-' + i,
      val: w,
      line: bad ? '#B3251C' : known ? '#1F6F63' : w ? '#C8843A' : '#D9D2C5',
      bg: bad ? 'rgba(179,37,28,.05)' : '#F7F3EA',
      showSug: s.ui.rwFocus === i && cands.length > 0,
      sugs: cands.map((sw) => ({ w: sw, pick: () => act.pickWord(i, sw) })),
      onIn: (v: string) => act.onWord(i, v),
      onFocus: () => act.focusWord(i),
      // Delayed, so a mousedown on a suggestion lands before the menu closes.
      onBlur: () => act.blurWord(i),
      onKey: (e: { key: string; preventDefault(): void }) => act.onWordKey(i, e),
    };
  });

  const restorable = complete && !!check?.ok && !s.restorePending;

  // ------------------------------------------------------- your own profile

  const mine = cs.profile;
  const minePhotos = mine?.photos ?? [];
  const minePrompts = promptCards(mine?.prompts ?? []);
  const myThumb = thumb(minePhotos, mine?.displayName ?? '');

  // ------------------------------------------------------------ date of birth

  const dob = { day: Number(s.ui.dobD), month: Number(s.ui.dobM), year: Number(s.ui.dobY) };
  const dobFilled = !!(s.ui.dobD && s.ui.dobM && s.ui.dobY.length === 4);
  const dobAge = dobFilled ? ageOn(dob) : null;
  const dobUnder = dobAge !== null && dobAge < LIMITS.minAge;

  // ------------------------------------------------------------ the editor

  const d = s.ui.edit;
  const cats = promptCategories();
  const pickCat = s.ui.pickCat || cats[0] || '';
  const used = new Set((d?.prompts ?? []).map((q) => q.id));
  const offered = promptCatalogue().filter((q) => q.category === pickCat && !used.has(q.id));

  // ------------------------------------------------------------- the budget
  //
  // Two numbers, and the second is the one that binds: 200 KB for any one photo
  // and a megabyte across all six. Shown the way a form shows characters
  // remaining, and never in the colours of an error -- somebody adding a sixth
  // photo has done nothing wrong, and the honest thing to say when the
  // megabyte is gone is that it is gone.

  const draftPhotos = d?.photos ?? [];
  const spent = draftPhotos.reduce((n, ph) => n + photoBytes(ph.url), 0);
  const left = Math.max(0, LIMITS.photosBytes - spent);

  // ------------------------------------------------------------ the cropper

  const cr = s.crop;
  // The frame is 4:5 and so is the crop, so one scale serves both axes. The
  // percentages are of the frame for `left`/`top` and of the image itself for
  // the translate, which is what puts the same source rectangle on screen that
  // `cropBox` is about to hand to the canvas. If these two ever disagreed the
  // preview would be a lie about the one thing this screen is for.
  const cropImgStyle: Record<string, string> = cr
    ? {
        position: 'absolute',
        width: (cr.img.naturalWidth / (cr.baseW / cr.zoom)) * 100 + '%',
        height: 'auto',
        maxWidth: 'none',
        left: cr.ox * 100 + '%',
        top: cr.oy * 100 + '%',
        transform: `translate(${-cr.ox * 100}%,${-cr.oy * 100}%)`,
      }
    : {};
  const cropOut = cr ? outputSize(cropBox(cr, cr)) : null;

  return {
    accent,
    epoch: String(epoch),
    // From the engine, not arithmetic on the current epoch.
    nextEpoch: String(nextEpochNo),
    isLoading: screen === 'loading',
    isGate: screen === 'gate',
    isPhrase: screen === 'phrase',
    isVerify: screen === 'verify',
    isRestore: screen === 'restore',
    isSetup: screen === 'setup',
    isProfile: inApp && s.ui.nav === 'profile',
    isDiscover: inApp && s.ui.nav === 'discover',
    isMatches: inApp && s.ui.nav === 'matches',
    isBoard: inApp && s.ui.nav === 'board',
    hasError: !!cs.error,
    errorText: cs.error || '',
    // A like waits until it is answered, so one held by a committee that has
    // since stood down goes to the next committee instead. Said plainly, in
    // those terms: this is the one moment the rotation is visible from the
    // outside, and "syncing" would spend it on nothing.
    resentToast: s.ui.resent > 0,
    resentLead: 'Welcome back.',
    resentLine:
      `Re-sending ${s.ui.resent} pending ${s.ui.resent === 1 ? 'like' : 'likes'} ` +
      "to a new group — the previous one's term had ended.",
    idShort: cs.userId ? short(cs.userId) : '—',
    chainLen: String(cs.chain.length),
    // A broken chain is an alarm. Everything below carries it through to a
    // full-width band and a red fingerprint, not a quiet badge.
    chainPip: cs.chain.verified ? '#1F6F63' : '#B3251C',
    chainPipDark: cs.chain.verified ? '#4FBFA8' : '#FF6A5E',
    chainPipFg: cs.chain.verified ? '#1E5A51' : '#B3251C',
    chainPipLabel: cs.chain.verified ? 'history verified' : 'HISTORY BROKEN',
    chainCardLine: cs.chain.verified ? '#2C2A26' : '#B3251C',
    tampered: !cs.chain.verified,
    navItems: nav,
    people,
    matches,
    rows,
    filterChips,
    fingerprint,
    headGrouped: (head.match(/.{1,8}/g) || []).join(' '),
    legend: [
      { c: '#8E877B', t: 'setup — real identity keys, public data' },
      { c: '#4FBFA8', t: 'a decision, from someone' },
      { c: '#8B93D6', t: 'committee working' },
      { c: '#E08258', t: 'a share of an answer' },
    ],
    rowPad: dense ? '5px' : '9px',
    rowFont: dense ? '11px' : '12px',
    canTrace: !!tracePair,
    traceOn: s.ui.traceOn,
    toggleTrace: act.toggleTrace,
    traceLine: s.ui.traceOn ? '#4FBFA8' : '#2C2A26',
    traceBg: s.ui.traceOn ? 'rgba(79,191,168,.12)' : 'transparent',
    traceFg: s.ui.traceOn ? '#4FBFA8' : '#7C7568',
    traceNote:
      s.ui.traceOn && tracePair
        ? 'Every post your last decision produced, filtered by pair: ' +
          traced.length +
          ' of them, from ' +
          new Set(traced.map((r) => r.author_hex)).size +
          ' distinct authors, none of which is your identity key — and no field here that could be joined back to a person. The filter runs locally; the pair id is something only you and they know to look for.'
        : '',
    // Keyed by position, not by content: the log only ever grows at the front,
    // and a content key would remount all 120 rows on every line written.
    eventRows: cs.events.slice(0, 120).map((e, i) => ({
      key: String(i),
      t: clock(e.atMs).slice(0, 8),
      fg: e.level === 'error' ? '#B3251C' : e.level === 'warn' ? '#8A5A20' : '#5C5548',
      text: e.text,
    })),
    noMatches: matches.length === 0,
    noPeople: people.length === 0,
    noPeopleLabel:
      cs.directory.length === 0
        ? 'Nobody has published a profile on this board yet.'
        : 'You have decided about everyone here. New profiles appear as people arrive — a small board runs out quickly, and that is ordinary.',
    remainingLabel: remaining === 0 ? 'last one' : `${remaining} more after this`,
    // Offered once the card is no longer a decision to make. That includes a
    // decision still in flight: the other person may take hours to answer, and
    // a queue that waits on them is a queue nobody can use. The outcome is not
    // lost -- a match turns up on Matches whenever it resolves.
    showNext: !!pinned && pinned.state !== 'undecided',
    nextLabel: remaining > 0 ? 'Next person' : 'Done for now',
    nextPerson: act.nextPerson,
    goMatches: () => act.setNav('matches'),
    holdEnd: act.holdEnd,

    // --- the draw, in the sidebar and nowhere else
    //
    // Two rows, because there are always two true things: a committee is
    // serving this epoch, and the next one is being drawn. Every state below is
    // ordinary and none is styled as a fault -- on a board with a handful of
    // people, "two more needed" is simply what a quiet hour looks like.

    // Row one: the epoch now running. Settled before it began.
    nowHead:
      nowCase === 'open'
        ? 'Committee serving'
        : nowCase === 'starting'
          ? 'Committee starting'
          : nowCase === 'none'
            ? 'No committee this epoch'
            : 'Reading the board',
    nowSub:
      nowCase === 'unknown'
        ? 'the draw is a function of the whole log, so it waits for the replay'
        : nowCase === 'open'
        ? 'decisions go out immediately'
        : nowCase === 'starting'
          ? 'publishing their key shares'
          : // `entrants_too_late` counts the entrants that were too late, not all
        // of them. Saying nobody was in time when some were would be a
        // different claim, and a false one.
        tooLate > 0 && tooLate === (draw?.entrants ?? 0)
          ? 'nobody had registered in time for its draw'
          : tooLate > 0
            ? 'too few of its entrants had registered in time'
            : 'too few entered the draw for it',

    // Row two: the draw that is open, which is next epoch's. This is the only
    // one anybody can still affect, and the only place a headcount belongs.
    // The names stay `draw*`: with the lookahead there is only one draw open at
    // any moment and this is it. The epoch now running was drawn an epoch ago.
    drawLabel: nextCase === 'unknown' ? 'DRAW' : `EPOCH ${nextEpochNo} · DRAW`,
    drawHead:
      nextCase === 'drawn'
        ? 'Committee drawn'
        : nextCase === 'short'
          ? shortfall
          : nextCase === 'ineligible'
            ? 'No committee drawn yet'
            : 'Reading the draw',
    drawSub:
      nextCase === 'drawn'
        ? drawnNext
          ? 'you are on it for now — entry stays open until the boundary'
          : 'it takes over at the boundary; entry stays open until then'
        : nextCase === 'short'
          ? `${nextEntrants} of ${minEntrants} entered` + (draw?.entered ? ' · you are in' : '')
          : nextCase === 'ineligible'
            ? `${nextEntrants} entered · a draw only counts people who registered before it opened`
            : 'waiting for this device to catch up with the board',
    // Only where a count of people is the thing being waited on. Against a drawn
    // committee, or a full draw waiting on eligibility, the pips would be
    // measuring the wrong thing.
    drawPipsOn: nextCase === 'short',
    drawTicks: Array.from({ length: minEntrants }, (_, i) => ({
      key: i,
      bg: i < nextEntrants ? '#1F6F63' : '#DBD4C6',
    })),

    // Drawn for next epoch, and the key share for it is being made now. This is
    // the whole point of drawing ahead, and it is a real thing happening on
    // this device, so it says so rather than looking idle.
    drawnNext: drawnNext && !serving,
    // Counted from one, here and in every other line a person reads. The seat
    // is 0-based everywhere it means something -- it indexes the roster, seeds
    // the key share, and goes on the wire that way -- but "member 0 of three"
    // reads as a bug to somebody who has never seen an array.
    drawnNextLine: `Drawn for epoch ${nextEpochNo} as member ${(nextSeat ?? 0) + 1} of three.`,
    // True for the whole epoch, because nothing here can see whether the search
    // is running, done, or about to be retried. A line that said "preparing
    // now" would go on saying it long after it finished.
    drawnNextSub: 'Its key share is prepared during this epoch, so it serves from its first second.',
    // Serving now and drawn again. Worth saying, because otherwise the end of
    // the epoch reads as the end of duty.
    servingAgain: drawnNext && serving,
    servingAgainLine: `Drawn again for epoch ${nextEpochNo}.`,
    // "Ends when the next epoch is drawn" was true when the draw happened at
    // the boundary. It happens an epoch earlier now, so the next epoch is
    // already drawn while this one is still being served -- and whether this
    // device serves it again is a thing the app can already answer.
    dutyEndsLine: drawnNext
      ? `Duty ends when epoch ${nextEpochNo} begins — and this device is drawn again for it, so it carries straight on. That key share is being prepared already.`
      : `Duty ends when epoch ${nextEpochNo} begins. Your key share is discarded, the panel closes, and nothing about this device changes.`,

    // One line on the card, because the block explaining it lives in the rail
    // now and repeating it here would just be the same paragraph twice. What it
    // points at is the draw somebody can still do something about.
    drawCardLine:
      nowCase === 'open' || nowCase === 'unknown'
        ? ''
        : nowCase === 'starting'
          ? 'A decision is encrypted to the committee. Theirs is drawn and publishing its keys; this opens as soon as all three are up.'
          : nextCase === 'drawn'
            ? `A decision is encrypted to the committee. One is drawn for epoch ${nextEpochNo}, and this opens when it starts.`
            : nextCase === 'short'
              ? `A decision is encrypted to the committee. Until ${missing} more join the draw for epoch ${nextEpochNo}, there is nothing to encrypt it to.`
              : `A decision is encrypted to the committee. Epoch ${nextEpochNo}'s draw has the people but not yet the eligibility — a draw only counts those who registered before it opened.`,

    serving,
    dutyLine: serving ? '#221F1B' : '#DED7CA',
    dutyBg: serving ? '#FFFDF9' : 'transparent',
    dutyCursor: serving ? 'pointer' : 'default',
    // Amber and pulsing while a key share is being made, whether that is for
    // this epoch or the next one. Both are work in progress on this device.
    dutyPip: serving ? (keysReady ? '#1F6F63' : '#C8843A') : drawnNext ? '#C8843A' : '#C6BDAC',
    dutyPipAnim:
      (serving && !keysReady) || (!serving && drawnNext)
        ? 'softpulse 1.8s ease-in-out infinite'
        : 'none',
    dutyPipFg: serving ? (keysReady ? '#1E5A51' : '#8A5A20') : drawnNext ? '#8A5A20' : '#A79E8E',
    dutyPipLabel,
    dutyLine1: serving
      ? 'Committee member ' + (memberIndex + 1) + ' of three.'
      : '',
    // Only rendered while serving now; the draw itself is `drawHead`/`drawSub`
    // above it, which every device sees whether or not it was drawn.
    dutyLine2: keysReady
      ? rosterReady
        ? pairsServed === 0
          ? 'Answering pairs in the background.'
          : pairsServed + (pairsServed === 1 ? ' pair served, and unidentifiable.' : ' pairs served, none of them identifiable.')
        : 'Waiting for the other two members.'
      : s.restored
        ? 'Re-deriving your key share.'
        : 'Preparing your key share in the background.',
    dutyTitle: serving ? 'You are member ' + (memberIndex + 1) + ' this epoch.' : 'Not serving',
    dutyLinesOpen: !(serving && s.ui.notice),
    openDuty: act.openDuty,
    closeDuty: act.closeDuty,
    drawerOpen: serving && s.ui.drawer,
    keygenRunning: serving && !keysReady,
    kgStages,
    kgElapsed: s.kgElapsed.toFixed(1) + 's',
    kgTitle: s.restored ? 'Re-deriving your key share.' : 'Preparing your key share in the background.',
    kgSub: s.restored
      ? 'Restoring an identity is instant, but this one is serving this epoch, so its key share has to be rebuilt — the same 10 to 60 second search. Everything else is already back.'
      : 'Two large primes, 10 to 60 seconds, once per epoch. Nothing is blocked — keep browsing; this device just isn’t answering pairs yet.',
    modulusLabel: s.modulusBits ? String(s.modulusBits) : '—',
    slots,
    servingPairs,
    noPairs: servingPairs.length === 0,
    noPairsLabel:
      serving && !keysReady
        ? 'Not answering pairs until the key share is ready.'
        : 'No pairs in flight right now.',
    pairsServed: String(pairsServed),
    // Both counts, in the space the design gave one. `pairs_completed` is the
    // subset that ran all the way to a posted share.
    pairsServedSub: pairsServed > 0 ? pairsCompleted + ' completed' : 'this epoch',
    rosterSize: String(rosterSize),
    rosterLabel: rosterReady ? 'ready' : 'assembling',
    isDeOwner: !!(c && c.is_de_owner),
    canDecide,
    // The open draw's numbers, not the settled epoch's. Nothing renders these;
    // they are here so anything that reads them reads the live ones.
    entrants: String(nextEntrants),
    minEntrants: String(minEntrants),
    inDraw: draw ? draw.entered : false,
    committeeFormed,
    noticeOpen: serving && s.ui.notice,
    dismissNotice: act.dismissNotice,
    openDutyFromNotice: act.openDutyFromNotice,

    // --- gate, phrase, verify, restore
    createIdentity: act.createIdentity,
    goRestore: act.goRestore,
    backToGate: act.backToGate,
    backToPhrase: act.backToPhrase,
    phraseCells,
    requestPhrase: act.requestPhrase,
    copyPhrase: act.copyPhrase,
    copyLabel: s.ui.copied ? 'Copied to clipboard' : 'Copy 24 words',
    toVerify: act.toVerify,
    skipBackup: act.skipBackup,
    markBackedUp: act.markBackedUp,
    confirmBackup: () => {
      if (vDone) act.markBackedUp();
    },
    vFields,
    vDone,
    vBg: vDone ? '#221F1B' : '#D9D2C5',
    vCursor: vDone ? 'pointer' : 'not-allowed',
    vSlotLabel: s.ui.vSlots.map((n) => n + 1).join(', '),
    rwWords,
    onPasteWords: act.onPasteWords,
    rwFilled: rwFilledCount + ' of 24',
    rwOk: complete && !!check?.ok,
    rwMsgShow: !!rwMsg && (badIndex === null || badIndex !== s.ui.rwFocus),
    rwMsg,
    rwBtnBg: restorable ? '#221F1B' : '#D9D2C5',
    doRestore: act.doRestore,
    importMsg: s.ui.importMsg,
    hasImportMsg: !!s.ui.importMsg,
    onImportFile: act.onImportFile,

    // --- identity drawer
    // `skipped` warns as loudly as `pending`: declining to write the words down
    // does not make the identity any less breakable.
    notBackedUp: s.hasIdentity && s.backup !== 'done' && inApp,
    backedUp: s.backup === 'done',
    openSettings: act.openSettings,
    closeSettings: act.closeSettings,
    settingsOpen: inApp && s.ui.settings,
    revealed: s.ui.reveal,
    doReveal: act.doReveal,
    doHide: act.doHide,
    hideablePhrase: !s.ui.reveal,
    exportKeystore: act.exportKeystore,
    exportLabel: s.ui.exported ? 'Written to your downloads' : 'Export keystore file',
    resetIdle: !s.ui.resetArmed,
    resetArmed: s.ui.resetArmed,
    armReset: act.armReset,
    cancelReset: act.cancelReset,
    doReset: act.doReset,
    resetWarnLine:
      s.backup === 'done'
        ? 'You have confirmed your phrase, so this device can be rebuilt from it.'
        : 'You have not confirmed your recovery phrase. Without it there is nothing to rebuild from.',
    resetWarnFg: s.backup === 'done' ? '#8B8375' : '#8E1B14',
    resetWarnBg: s.backup === 'done' ? 'transparent' : 'rgba(179,37,28,.06)',
    resetWarnLn: s.backup === 'done' ? '#E1DACD' : '#B3251C',

    // --- your profile, as everyone else sees it
    profileName: mine?.displayName || '—',
    myBio: mine?.bio || 'No bio.',
    myAge: mine?.age ? String(mine.age) : '',
    myInitial: myThumb.initial,
    myAvatarUrl: myThumb.avatarUrl,
    myHasAvatar: myThumb.hasAvatar,
    myNoAvatar: myThumb.noAvatar,
    myPhotos: photoTiles(minePhotos),
    myHasPhotos: minePhotos.length > 0,
    myPrompts: minePrompts,
    myHasPrompts: minePrompts.length > 0,
    myEmpty: !!mine && minePhotos.length === 0 && minePrompts.length === 0,
    savedToast: s.ui.saved !== null,
    savedLabel:
      s.ui.saved === 'unchanged'
        ? 'That is already on the board, from an earlier post — so nothing was added, and the newest version is unchanged.'
        : 'Updated. The new version is what other devices will show.',
    // A no-op is worth saying, but it is not the green of something achieved.
    savedLine: s.ui.saved === 'unchanged' ? '#C8843A' : '#1F6F63',
    savedBg: s.ui.saved === 'unchanged' ? 'rgba(200,132,58,.07)' : 'rgba(31,111,99,.06)',
    savedFg: s.ui.saved === 'unchanged' ? '#6B4818' : '#1E5A51',
    // Never "once" as a default. On the profile screen the board has already
    // answered, and before that there is nothing to describe.
    profileVersions: cs.profileVersions <= 1 ? 'once' : cs.profileVersions + ' times',

    // --- the record inspector
    recOpen: !!openRec,
    closeRecord: act.closeRecord,
    rec: {
      seq: openRec ? String(openRec.seq) : '',
      time: openRec ? clock(openRec.posted_at_ms) : '',
      kind: openRec?.kind ?? '',
      kindColor: openRec ? kindColor(openRec.kind) : '#8E877B',
      // Shown whole, and labelled for what it is. On a like submission this is
      // a per-pair pseudonym; joining it against the directory is the one thing
      // this screen must never do, so nothing here looks anybody up.
      author: openRec?.author_hex ?? '',
      pair: openRec?.pair_id_hex ?? 'none — this record does not belong to a pair',
      hash: openRec?.hash_hex ?? '',
      bytes: openRec ? `${openRec.bytes} B` : '',
      fresh: openRec
        ? openRec.fresh
          ? 'new to the log'
          : 'already present — the board kept the first copy'
        : '',
      note: 'Exactly the bytes this device verified, in the order they arrived. Nothing here is parsed: a decision is a wall of hex whichever way you look at it, and the only fields anyone can read are the ones that were never private.',
      // One block. The design draws a row per field, but naming fields means
      // deciding where each one starts, and that is decoding -- on the single
      // screen whose whole claim is that nothing gets decoded. Offsets and a
      // length are arithmetic on the array and stay.
      offset: '0x0000',
      name: 'record',
      len: openRec ? `${openRec.bytes} bytes` : '',
      hex: s.recHex,
      hexPending: !!openRec && s.recHex === null,
    },

    // --- the editor
    openEdit: act.openEdit,
    closeEdit: act.closeEdit,
    editOpen: inApp && s.ui.editOpen && !!d,
    editFormOpen: !s.ui.pickOpen,
    eName: d?.name ?? '',
    eBio: d?.bio ?? '',
    // Read-only, and not a field. The date it comes from was asked once and is
    // not offered again; what is shown is what the board currently holds.
    eAgeLabel: mine ? String(mine.age) : '—',
    // Bytes, not characters, because that is what the engine counts. A name of
    // emoji runs out sooner than a name of latin letters, and the counter has
    // to say so or the form is lying about how much room is left.
    eNameCount: byteLength(d?.name ?? '') + '/' + LIMITS.displayName,
    eBioCount: byteLength(d?.bio ?? '') + '/' + LIMITS.bio,
    onEName: (v: string) => act.setEdit({ name: clampBytes(stripControl(v), LIMITS.displayName) }),
    onEBio: (v: string) => act.setEdit({ bio: clampBytes(v, LIMITS.bio) }),
    ePhotos: draftPhotos.map((ph, i) => ({
      key: i,
      // The first photo is the avatar, so the label says so rather than leaving
      // somebody to work out why reordering changed the circle by their name.
      n: i === 0 ? 'PHOTO 1 · ALSO YOUR AVATAR' : 'PHOTO ' + (i + 1),
      url: ph.url,
      has: !!ph.url,
      size: sizeLabel(photoBytes(ph.url)),
      degraded: ph.degraded,
      degradedLabel: 're-encoded further to fit the budget',
      up: () => act.movePhoto(i, -1),
      down: () => act.movePhoto(i, 1),
      drop: () => act.dropPhoto(i),
    })),
    ePhotoCount: draftPhotos.length + ' of ' + LIMITS.photos,
    // A budget being spent, not a wall being hit. Two greens alternating, so
    // six photos read as six things rather than as one bar getting closer to a
    // limit -- and no red at any point, because there is nothing wrong here.
    spentLabel: sizeLabel(spent),
    leftLabel: sizeLabel(left),
    budgetBar: draftPhotos.map((ph, i) => ({
      key: i,
      w: Math.min(100, (photoBytes(ph.url) / LIMITS.photosBytes) * 100) + '%',
      bg: i % 2 ? '#2E7D6F' : '#1F6F63',
    })),
    budgetNote: '200 KB each, 1 MB across all six — six modest photos or two excellent ones, whichever you prefer.',
    // Not offered past the ceiling rather than offered and then refused.
    canAddPhoto: !!d && draftPhotos.length < LIMITS.photos && spent < LIMITS.photosBytes,
    budgetFull: !!d && draftPhotos.length < LIMITS.photos && spent >= LIMITS.photosBytes,
    photoCeiling: !!d && draftPhotos.length >= LIMITS.photos,
    photoBusy: s.ui.photoBusy,
    // Shown in the cropper while it is open, and in the editor otherwise: a
    // refusal belongs next to the thing that was refused.
    photoMsg: s.ui.photoMsg,
    hasPhotoMsg: !!s.ui.photoMsg,
    chooseFile: act.chooseFile,
    onDragOver: () => act.setDragOver(true),
    onDragLeave: () => act.setDragOver(false),
    dropLine: s.ui.dragOver ? '#221F1B' : '#C6BDAC',
    dropBg: s.ui.dragOver ? '#F2EDE3' : 'transparent',

    // --- the cropper
    cropOpen: !!cr,
    cropSrc: cr?.src ?? '',
    cropImgStyle,
    cropZoom: cr?.zoom ?? 1,
    cropOx: cr?.ox ?? 0.5,
    cropOy: cr?.oy ?? 0.5,
    // What was chosen, and what will be published. Both, because the difference
    // between them is the whole reason this step exists.
    cropOrig: cr ? sizeLabel(cr.bytes) : '',
    cropOut: cropOut ? cropOut.w + '×' + cropOut.h : '',
    cropRoom: sizeLabel(roomFor(spent)),
    setZoom: (v: number) => act.setCrop('zoom', v),
    setOx: (v: number) => act.setCrop('ox', v),
    setOy: (v: number) => act.setCrop('oy', v),
    cancelCrop: act.cancelCrop,
    commitCrop: act.commitCrop,
    ePrompts: (d?.prompts ?? []).flatMap((pr, i) => {
      const def = promptById(pr.id);
      return def
        ? [
            {
              key: pr.id,
              q: def.text,
              cat: def.category,
              a: pr.answer,
              count: byteLength(pr.answer) + '/' + LIMITS.promptAnswer,
              onIn: (v: string) => act.setAnswer(i, clampBytes(v, LIMITS.promptAnswer)),
              drop: () => act.dropPrompt(i),
            },
          ]
        : [];
    }),
    canAddPrompt: !!d && d.prompts.length < LIMITS.prompts && !s.ui.pickOpen,
    promptSlots: (d?.prompts.length ?? 0) + ' of ' + LIMITS.prompts,
    openPick: act.openPick,
    closePick: act.closePick,
    pickOpen: s.ui.pickOpen,
    pickCats: cats.map((cat) => ({
      key: cat,
      label: cat,
      bg: pickCat === cat ? '#221F1B' : 'transparent',
      fg: pickCat === cat ? '#FFFDF9' : '#6B6459',
      line: pickCat === cat ? '#221F1B' : '#D9D2C5',
      go: () => act.setPickCat(cat),
    })),
    // A prompt already answered is not offered again: the engine refuses the
    // same id twice, and a card that appeared twice would be a broken profile
    // rather than a choice.
    pickList: offered.map((q) => ({ key: q.id, text: q.text, go: () => act.addPrompt(q.id) })),
    pickEmpty: offered.length === 0,
    saveProfile: act.saveProfile,
    saveBg: d && d.name.trim() ? '#221F1B' : '#D9D2C5',

    pName: s.ui.pName,
    pBio: s.ui.pBio,
    // The same clamps as the editor, from the same constants. First run posts a
    // profile through the same call, so it can fail in all the same ways.
    onName: (v: string) => act.setName(clampBytes(stripControl(v), LIMITS.displayName)),
    onBio: (v: string) => act.setBio(clampBytes(v, LIMITS.bio)),
    nameCount: byteLength(s.ui.pName) + '/' + LIMITS.displayName,
    bioCount: byteLength(s.ui.pBio) + '/' + LIMITS.bio,

    // --- date of birth, asked once
    dobD: s.ui.dobD,
    dobM: s.ui.dobM,
    dobY: s.ui.dobY,
    onDobD: (v: string) => act.setDob('D', v),
    onDobM: (v: string) => act.setDob('M', v),
    onDobY: (v: string) => act.setDob('Y', v),
    onDobBlur: act.touchDob,
    dobLine: dobFilled && dobAge === null ? '#C8843A' : dobUnder ? '#B3251C' : '#D9D2C5',
    dobAgeShown: dobAge !== null && !dobUnder,
    dobAgeLabel: dobAge === null ? '' : String(dobAge),
    dobInvalid: dobFilled && dobAge === null,
    // Only once the field has been left, so nobody is told their birthday is
    // wrong while they are halfway through typing the year.
    dobUnder: dobUnder && s.ui.dobTouched,
    // Plain, and once. No count of attempts: nothing here checks anything, and
    // a counter would imply a check that does not exist. Somebody can simply
    // type another date, and pretending otherwise would be the lie.
    dobUnderMsg: 'You must be 18 or over to use this. Nothing was published and nothing was recorded.',

    postProfile: act.publish,
    // Dark only when the button can do something: an identity to sign with, a
    // name, and a date that clears eighteen.
    postBg: cs.ready && s.ui.pName.trim() && dobAge !== null && !dobUnder ? '#221F1B' : '#D9D2C5',
  };
}

export type Vals = ReturnType<typeof derive>;
