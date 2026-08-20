/**
 * The rail, the screens, and every piece of state that is not protocol.
 *
 * `ClientState` arrives from `client.subscribe` and is never written to here.
 * Everything else -- which screen, which filters, whether a confirm is open --
 * is local, because none of it is anybody else's business and none of it
 * survives a reload.
 *
 * The one thing held apart from all of it is the recovery phrase. It is fetched
 * on request, kept in its own piece of state for exactly as long as a screen is
 * showing it, and dropped. It is never in `ClientState`, never logged, never in
 * an error.
 */

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { clearIdentity } from './client';
import type { Client, ClientState, MyProfile } from './client';
import {
  ageOn,
  backupStateFor,
  boardConfig,
  boardLengthAtBoot,
  loadDob,
  paillierBits,
  saveDob,
  saveBackupState,
  type BackupRecord,
  type BackupState,
  type Dob,
} from './boot';
import {
  DESIGN,
  INITIAL_UI,
  MONO,
  PHRASE_WORDS,
  SANS,
  SERIF,
  baseScreen,
  candidates,
  derive,
  draftFrom,
  isWord,
  profileFrom,
  sameProfile,
  type Actions,
  type CropSession,
  type Draft,
  type Nav,
  type Step,
  type UiState,
} from './derive';
import { cropBox, encode, loadImage, releaseImage, roomFor } from './photo';
import DutyCard from './committee/DutyCard';
import DutyDrawer from './committee/DutyDrawer';
import Gate from './identity/Gate';
import Phrase from './identity/Phrase';
import Restore from './identity/Restore';
import SettingsDrawer from './identity/SettingsDrawer';
import Verify from './identity/Verify';
import BulletinBoard from './screens/BulletinBoard';
import Discover from './screens/Discover';
import EditProfile from './screens/EditProfile';
import FirstRun from './screens/FirstRun';
import Loading from './screens/Loading';
import Matches from './screens/Matches';
import PhotoCropper from './screens/PhotoCropper';
import RecordInspector from './screens/RecordInspector';
import YourProfile from './screens/YourProfile';
import { Hov } from './ui';
import { LIMITS, checkPhrase, photoBytes, profileFault } from './worker';

/** Three positions to read back. A transcription check, so any randomness does. */
function pickSlots(): number[] {
  const seen = new Set<number>();
  const buf = new Uint8Array(1);
  while (seen.size < 3) {
    crypto.getRandomValues(buf);
    seen.add(buf[0] % PHRASE_WORDS);
  }
  return [...seen].sort((a, b) => a - b);
}

export default function App({
  client,
  hasIdentity: hadIdentity,
  backupRecord,
}: {
  client: Client;
  hasIdentity: boolean;
  backupRecord: BackupRecord | null;
}) {
  const [cs, setCs] = useState<ClientState>(() => client.state);
  const [ui, setUi] = useState<UiState>(INITIAL_UI);
  const [kgElapsed, setKgElapsed] = useState(0);
  const [modulusBits, setModulusBits] = useState<number | null>(null);
  const [hasIdentity, setHasIdentity] = useState(hadIdentity);

  /** The 24 words. Held only while a screen is showing them. */
  const [words, setWords] = useState<string[] | null>(null);
  const [backup, setBackup] = useState<BackupRecord | null>(backupRecord);
  const [restorePending, setRestorePending] = useState(false);
  const [restored, setRestored] = useState(false);
  /** The bytes of the record being inspected. Held only while it is open. */
  const [recHex, setRecHex] = useState<string | null>(null);
  /**
   * The date of birth on this device, once read.
   *
   * Never rendered, never published, never sent to the worker. It is here for
   * two jobs: supplying an age at publish time, and noticing when a birthday
   * has moved it on.
   */
  const [dob, setDob] = useState<Dob | null>(null);
  /**
   * The photo being cropped.
   *
   * Held here rather than in `UiState` because it carries a decoded image and
   * an object URL, which are things to be let go of rather than plain data to
   * be forgotten. Nothing in it has been added to the draft yet: cancelling
   * leaves the gallery exactly as it was.
   */
  const [crop, setCrop] = useState<CropSession | null>(null);

  // Mirrors, so the handlers below can be stable and still read current state.
  const csRef = useRef(cs);
  csRef.current = cs;
  const uiRef = useRef(ui);
  uiRef.current = ui;
  const wordsRef = useRef(words);
  wordsRef.current = words;
  const cropRef = useRef(crop);
  cropRef.current = crop;

  const holdRef = useRef<{ uid: string; like: boolean } | null>(null);
  const holdTimer = useRef<number | null>(null);
  const copyTimer = useRef<number | null>(null);
  const blurTimer = useRef<number | null>(null);
  /** A create or restore is waiting on `ready`, and what to do when it lands. */
  const awaiting = useRef<'create' | 'restore' | null>(null);
  /** How the identity now arriving got here, so its backup state is right. */
  const adopted = useRef<'phrase' | 'file' | null>(null);
  /** seq -> when this device first saw it. Drives the row-arrival flash only. */
  const arrivals = useRef(new Map<number, number>());

  useEffect(() => client.subscribe(setCs), [client]);

  useEffect(() => {
    void loadDob().then(setDob);
  }, []);

  const dobRef = useRef(dob);
  dobRef.current = dob;

  /**
   * An age this device can publish, or null if it has no business claiming one.
   *
   * The date is the source when there is one. When there is not -- a device
   * rebuilt from a recovery phrase holds no local state at all -- the published
   * age stands: it is what the board already says, and re-stating it is not the
   * same as inventing it.
   */
  const publishableAge = useCallback((): number | null => {
    const d = dobRef.current;
    return (d && ageOn(d)) ?? csRef.current.profile?.age ?? null;
  }, []);

  /** Write the backup state and keep the copy this render reads from in step. */
  const record = useCallback((userId: string, state: BackupState) => {
    setBackup({ userId, state });
    void saveBackupState(userId, state);
  }, []);

  useEffect(() => {
    if (cs.ready) setModulusBits(paillierBits());
  }, [cs.ready]);

  /**
   * A seat has appeared. Nobody asked for it, so the notice is the first this
   * person hears of it -- raised once per epoch drawn, and never again for the
   * same one.
   */
  const noticedEpoch = useRef<number | null>(null);
  useEffect(() => {
    const c = cs.committee;
    if (!c) return;
    if (noticedEpoch.current === c.epoch) return;
    noticedEpoch.current = c.epoch;
    setUi((u) => ({ ...u, notice: true }));
  }, [cs.committee]);

  /**
   * A create or a restore has come back with an identity.
   *
   * Nothing here navigates. It records the one fact each route establishes and
   * lets the routing follow, which is what makes the same thing happen on a
   * reload as on the click.
   */
  useEffect(() => {
    if (!cs.ready || !cs.userId || awaiting.current === null) return;
    const what = awaiting.current;
    awaiting.current = null;
    setHasIdentity(true);

    if (what === 'create') {
      // Written before the phrase screen can render, so a reload during it comes
      // back to the phrase rather than past it.
      record(cs.userId, 'pending');
      setUi((u) => ({ ...u, step: null }));
      return;
    }

    // Restored from the words themselves, which is a stronger demonstration of
    // holding them than the three-word check the verify step asks for. Recording
    // anything else here would have the drawer tell somebody who just typed all
    // 24 that their phrase is not saved.
    record(cs.userId, adopted.current === 'phrase' ? 'done' : 'pending');
    setRestorePending(false);
    setRestored(true);
    setUi((u) => ({
      ...u,
      step: null,
      nav: 'discover',
      rw: new Array(PHRASE_WORDS).fill(''),
      rwFocus: null,
      restoreMsg: '',
      importMsg: '',
    }));
  }, [cs.ready, cs.userId, record]);

  /** A restore the engine or the board refused, shown against the phrase. */
  useEffect(() => {
    if (!cs.error || awaiting.current !== 'restore') return;
    awaiting.current = null;
    setRestorePending(false);
    setUi((u) => ({ ...u, restoreMsg: cs.error ?? '' }));
  }, [cs.error]);

  // The board has handed back at least as much history as it said it had when
  // this page loaded, so `hasPublishedProfile` now means what it says.
  const caughtUp = cs.chain.length >= boardLengthAtBoot();
  const backupState = backupStateFor(backup, cs.userId);
  const base = baseScreen({
    hasIdentity,
    ready: cs.ready,
    backup: backupState,
    caughtUp,
    hasPublishedProfile: cs.hasPublishedProfile,
  });

  const keysReady = !!cs.committee && cs.committee.keys_ready;
  const keygenRunning = !!cs.committee && !keysReady;

  /**
   * When the key search started, as this device saw it.
   *
   * The engine reports a seat with `keys_ready: false` from the moment the draw
   * lands, so the first sighting of that is the honest start of the clock.
   */
  const keygenSince = useRef<number | null>(null);
  if (keygenRunning && keygenSince.current === null) keygenSince.current = Date.now();
  if (!keygenRunning) keygenSince.current = null;

  useEffect(() => {
    if (!keygenRunning || !ui.drawer) return;
    const tick = () => setKgElapsed((Date.now() - (keygenSince.current ?? Date.now())) / 1000);
    tick();
    const t = window.setInterval(tick, 100);
    return () => window.clearInterval(t);
  }, [keygenRunning, ui.drawer]);

  useEffect(
    () => () => {
      for (const t of [holdTimer, copyTimer, blurTimer]) {
        if (t.current !== null) window.clearTimeout(t.current);
      }
    },
    [],
  );

  /**
   * Escape closes whatever is over the page, innermost first.
   *
   * One listener rather than one per surface, so the order is stated in a place
   * where it can be read: the cropper sits above the editor and the record
   * inspector above everything, so those are the ones that go first.
   */
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      const u = uiRef.current;
      if (cropRef.current) {
        const c = cropRef.current;
        releaseImage(c);
        cropRef.current = null;
        setCrop(null);
        setUi((x) => ({ ...x, photoMsg: '' }));
      } else if (u.recSeq !== null) {
        setRecHex(null);
        setUi((x) => ({ ...x, recSeq: null }));
      } else if (u.editOpen) {
        setUi((x) => ({ ...x, editOpen: false, pickOpen: false, edit: null, photoMsg: '', dragOver: false }));
      } else if (u.settings) {
        setWords(null);
        setUi((x) => ({ ...x, settings: false, reveal: false, resetArmed: false }));
      } else if (u.drawer) {
        setUi((x) => ({ ...x, drawer: false }));
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  // Stamped during render so a row's first paint already knows it is new; an
  // effect would land a frame late and the animation would never play.
  useMemo(() => {
    const at = Date.now();
    const m = arrivals.current;
    for (const r of cs.records) if (!m.has(r.seq)) m.set(r.seq, at);
    if (m.size > 1200) {
      const live = new Set(cs.records.map((r) => r.seq));
      for (const seq of [...m.keys()]) if (!live.has(seq)) m.delete(seq);
    }
  }, [cs.records]);

  // ------------------------------------------------------------------ actions

  const patch = useCallback((p: Partial<UiState>) => setUi((u) => ({ ...u, ...p })), []);
  const step = useCallback((next: Step) => setUi((u) => ({ ...u, step: next })), []);

  const decide = useCallback(
    (uid: string, like: boolean) => {
      const p = csRef.current.directory.find((d) => d.user_id === uid);
      // A resolved pair is permanent and the engine refuses a second submission.
      // Never offer what would fail.
      if (!p || p.state !== 'undecided' || !p.reachable) return;
      client.decide(uid, like);
      // Pinned, so the card stays long enough to say what happened rather than
      // the queue jumping out from under the tap. "Next person" releases it.
      setUi((u) => ({ ...u, confirm: null, hold: null, traceUid: uid, currentId: uid }));
    },
    [client],
  );

  const holdEnd = useCallback(() => {
    holdRef.current = null;
    if (holdTimer.current !== null) {
      window.clearTimeout(holdTimer.current);
      holdTimer.current = null;
    }
    setUi((u) => (u.hold ? { ...u, hold: null } : u));
  }, []);

  const startHold = useCallback(
    (uid: string, like: boolean) => {
      holdRef.current = { uid, like };
      patch({ hold: { uid, like } });
      if (holdTimer.current !== null) window.clearTimeout(holdTimer.current);
      holdTimer.current = window.setTimeout(() => {
        holdTimer.current = null;
        const h = holdRef.current;
        holdRef.current = null;
        setUi((u) => ({ ...u, hold: null }));
        if (h && h.uid === uid && h.like === like) decide(uid, like);
      }, 660);
    },
    [decide, patch],
  );

  const publish = useCallback(() => {
    const s = csRef.current;
    const u = uiRef.current;
    if (!s.ready || !s.userId) return;
    const born: Dob = { day: Number(u.dobD), month: Number(u.dobM), year: Number(u.dobY) };
    const age = ageOn(born);
    // Under eighteen cannot proceed, and neither can a date that is not one.
    // The form says so already; this is the check that means it.
    if (age === null || age < LIMITS.minAge) {
      setUi((x) => ({ ...x, dobTouched: true }));
      return;
    }
    const profile = profileFrom({ name: u.pName, bio: u.pBio, photos: [], prompts: [] }, age);
    // The last check before the engine's. The form cannot produce a profile
    // that fails this -- which is exactly why it is worth asserting, since the
    // cost of the form being wrong is somebody's writing.
    if (profileFault(profile)) return;
    // Written before the post, so a device that publishes and then reloads
    // still knows when its next birthday is.
    setDob(born);
    void saveDob(born);
    client.postProfile(profile);
    // No screen change: setup gives way to the app when the board hands the
    // profile back, so a post the board rejects leaves the form where it is
    // rather than pretending it landed.
  }, [client]);

  /**
   * Birthdays happen, and the published age follows.
   *
   * An age is not a number that was true once. Leaving it frozen would make
   * every profile on the board quietly wrong within a year, so this compares
   * the date on the device against what is published and re-posts if they have
   * drifted apart. Runs only once the board has answered, so it cannot fire
   * against a profile that has not arrived yet.
   */
  const republishedFor = useRef<number | null>(null);
  useEffect(() => {
    if (!cs.ready || !cs.profile || !dob) return;
    const age = ageOn(dob);
    if (age === null || age === cs.profile.age) return;
    // Once per age, not once per render. `cs.profile` is a fresh object on every
    // update from the worker, and the published age does not move until the new
    // record comes back -- so without this the same post goes out repeatedly,
    // and each duplicate the board deduplicates would report itself as "already
    // on the board", which belongs to somebody pressing save, not to this.
    if (republishedFor.current === age) return;
    republishedFor.current = age;
    const next = { ...cs.profile, age };
    if (profileFault(next)) return;
    client.postProfile(next);
  }, [client, cs.ready, cs.profile, dob]);

  /** What this device last asked the board to hold, until the board holds it. */
  const submitted = useRef<MyProfile | null>(null);

  // ------------------------------------------------------------- the picker

  /** Let go of the decoded image behind a crop, whichever way it ended. */
  const dropCrop = useCallback(() => {
    const c = cropRef.current;
    if (c) releaseImage(c);
    cropRef.current = null;
    setCrop(null);
  }, []);

  /**
   * A file chosen or dropped. Decode it and open the cropper.
   *
   * Nothing is added to the draft here. The crop is chosen first and encoded
   * second, so what lands in the gallery is what somebody framed rather than
   * whatever the camera happened to be pointing at.
   */
  const chooseFile = useCallback(
    (file: File | null) => {
      if (!file) return;
      // One at a time. A second file dropped while the first is still decoding
      // would race it, and whichever settled last would win -- which is not
      // necessarily the one just dropped.
      if (uiRef.current.photoBusy) return;
      if (!/^image\//.test(file.type)) {
        setUi((u) => ({ ...u, dragOver: false, photoMsg: 'That file is not an image.' }));
        return;
      }
      dropCrop();
      setUi((u) => ({ ...u, dragOver: false, photoBusy: true, photoMsg: '' }));
      void loadImage(file).then(
        (l) => {
          // Centred, at the widest 4:5 the image contains: the crop somebody
          // would most likely have chosen, already chosen for them.
          const session = { ...l, zoom: 1, ox: 0.5, oy: 0.5 };
          cropRef.current = session;
          setCrop(session);
          setUi((u) => ({ ...u, photoBusy: false }));
        },
        () =>
          setUi((u) => ({
            ...u,
            photoBusy: false,
            photoMsg: 'This browser could not read that image. A JPEG, PNG or WebP will work.',
          })),
      );
    },
    [dropCrop],
  );

  /**
   * Encode the crop and put it in the draft.
   *
   * The ceiling is both caps at once -- the photo's own 200 KB and whatever is
   * left of the megabyte -- and the encoder searches quality downward to meet
   * it rather than refusing. Somebody who has just chosen a photo they like has
   * done nothing wrong, so a refusal is reserved for the case where quality has
   * actually run out, and it says so in those terms.
   */
  const commitCrop = useCallback(() => {
    const c = cropRef.current;
    const d = uiRef.current.edit;
    if (!c || !d || d.photos.length >= LIMITS.photos) return;
    // The search takes a visible moment on a large photo, and the button says
    // so. A second press during it would encode the same crop twice and add
    // both.
    if (uiRef.current.photoBusy) return;
    const spent = d.photos.reduce((n, ph) => n + photoBytes(ph.url), 0);
    setUi((u) => ({ ...u, photoBusy: true, photoMsg: '' }));
    void encode(c, cropBox(c, c), roomFor(spent)).then(
      (r) => {
        // The crop this was begun for is no longer the one open: the editor was
        // closed, or another file was chosen. Whatever came back belongs to a
        // draft that is not on screen, and adding it now would put a photo
        // somebody cancelled into a gallery they are looking at.
        if (cropRef.current !== c) {
          setUi((u) => ({ ...u, photoBusy: false }));
          return;
        }
        if (!r.ok) {
          // The cropper stays open, and the message is inside it: Cancel is
          // right there, and re-framing is the one thing that might still help.
          setUi((u) => ({ ...u, photoBusy: false, photoMsg: r.reason }));
          return;
        }
        dropCrop();
        setUi((u) =>
          u.edit && u.edit.photos.length < LIMITS.photos
            ? {
                ...u,
                photoBusy: false,
                photoMsg: '',
                edit: {
                  ...u.edit,
                  photos: u.edit.photos.concat([{ url: r.url, degraded: r.degraded }]),
                },
              }
            : { ...u, photoBusy: false },
        );
      },
      () =>
        setUi((u) => ({
          ...u,
          photoBusy: false,
          photoMsg: 'This browser could not encode that photo.',
        })),
    );
  }, [dropCrop]);

  /**
   * Publish an edit.
   *
   * The drawer stays open until the board hands the new version back, so a post
   * the board refuses leaves the work on screen rather than discarding it
   * behind an error band.
   */
  const saveProfile = useCallback(() => {
    const d = uiRef.current.edit;
    if (!d || !csRef.current.ready) return;
    const age = publishableAge();
    // No age, nothing to publish. Not reachable from the editor -- getting here
    // at all means a profile exists, and a profile carries an age.
    if (age === null) return;
    const profile = profileFrom(d, age);
    if (profileFault(profile)) return;
    // An edit that ends where it started is not an update. The board would
    // deduplicate it, append nothing and broadcast nothing -- and a drawer
    // waiting for a record that is never coming would hang for good.
    if (sameProfile(profile, csRef.current.profile)) {
      setUi((u) => ({ ...u, editOpen: false, pickOpen: false, edit: null }));
      return;
    }
    submitted.current = profile;
    client.postProfile(profile);
  }, [client]);

  /**
   * The board now holds what this device asked it to hold.
   *
   * Keyed on the profile itself rather than on a version count, because the
   * count also moves when the same identity publishes from somewhere else --
   * and closing this editor on somebody else's post would throw away an
   * unsaved draft and call it "Updated".
   */
  useEffect(() => {
    if (!submitted.current || !sameProfile(cs.profile, submitted.current)) return;
    submitted.current = null;
    setUi((u) => ({ ...u, editOpen: false, pickOpen: false, edit: null, saved: 'updated' }));
    const t = window.setTimeout(() => setUi((u) => ({ ...u, saved: null })), 2600);
    return () => window.clearTimeout(t);
  }, [cs.profile]);

  /**
   * The board already held that exact profile, from an earlier post.
   *
   * It appended nothing and will broadcast nothing, so the effect above would
   * wait for a record that is not coming. This is the other way a save ends.
   */
  const unchangedSeen = useRef(cs.profileUnchanged);
  useEffect(() => {
    if (cs.profileUnchanged <= unchangedSeen.current) return;
    unchangedSeen.current = cs.profileUnchanged;
    submitted.current = null;
    setUi((u) => ({ ...u, editOpen: false, pickOpen: false, edit: null, saved: 'unchanged' }));
    const t = window.setTimeout(() => setUi((u) => ({ ...u, saved: null })), 4200);
    return () => window.clearTimeout(t);
  }, [cs.profileUnchanged]);

  /**
   * Decisions have been sent on to a new committee.
   *
   * An announcement, so it takes itself away. Nothing here asks anything: the
   * re-send already happened, and the only thing left to do with it is say so.
   */
  const resentSeen = useRef(cs.resubmitted.seq);
  useEffect(() => {
    if (cs.resubmitted.seq <= resentSeen.current) return;
    resentSeen.current = cs.resubmitted.seq;
    setUi((u) => ({ ...u, resent: cs.resubmitted.count }));
  }, [cs.resubmitted]);

  /**
   * Its few seconds start when there is somebody to read it.
   *
   * The re-send happens while the board is still replaying, and the loading
   * overlay is opaque and covers the whole viewport -- so a timer started on
   * arrival would spend the announcement behind it and take it away before the
   * app appeared. Held until the shell is up, then it goes on its own.
   */
  useEffect(() => {
    if (ui.resent === 0 || !caughtUp) return;
    const t = window.setTimeout(() => setUi((u) => ({ ...u, resent: 0 })), 6000);
    return () => window.clearTimeout(t);
  }, [ui.resent, caughtUp]);

  const markBackedUpNow = useCallback(() => {
    const id = csRef.current.userId;
    if (id) record(id, 'done');
    // Nothing to navigate: `done` is what moves the flow on. From the identity
    // drawer it is only an acknowledgement, and closes the revealed words.
    setUi((u) => ({ ...u, step: null, reveal: false }));
    setWords(null);
  }, [record]);

  const doReset = useCallback(() => {
    // The backup record lives in the same store, so it goes with the identity.
    void clearIdentity().then(() => location.reload());
  }, []);

  const importFile = useCallback(
    (file: File | null) => {
      if (!file) return;
      void file
        .text()
        .then(async (text) => {
          const parsed: unknown = JSON.parse(text);
          const ok =
            typeof parsed === 'object' &&
            parsed !== null &&
            typeof (parsed as { master_hex?: unknown }).master_hex === 'string';
          if (!ok) throw new Error('not a keystore');

          // Clear first: an old committee key share belongs to the identity
          // being replaced, and serving with it would sign as a member this
          // device no longer is.
          await clearIdentity();
          await client.importKeystore(text, location.origin, boardConfig(), paillierBits());
          setBackup(null);
          adopted.current = 'file';

          if (uiRef.current.step === 'restore') {
            // No engine was running, so `ready` is about to arrive for the first
            // time and the restore completes on it.
            awaiting.current = 'restore';
            setRestorePending(true);
          } else {
            // A live engine is already running under the previous identity.
            // Reloading is the honest version of "this device is now that
            // identity", and avoids racing two engines in one worker.
            location.reload();
          }
        })
        .catch(() => patch({ importMsg: 'That file is not a keystore for this system.' }));
    },
    [client, patch],
  );

  const act: Actions = useMemo(
    () => ({
      setNav: (nav: Nav) => patch({ nav }),
      ask: (uid, like) => patch({ confirm: { uid, like } }),
      cancel: () => patch({ confirm: null }),
      startHold,
      holdEnd,
      decide,
      toggleFilter: (k) =>
        setUi((u) => ({
          ...u,
          filters: u.filters.indexOf(k) >= 0 ? u.filters.filter((x) => x !== k) : u.filters.concat([k]),
        })),
      clearFilters: () => patch({ filters: [] }),
      toggleTrace: () => setUi((u) => ({ ...u, traceOn: !u.traceOn })),
      toggleOpen: (p) => setUi((u) => ({ ...u, open: { ...u.open, [p]: !u.open[p] } })),
      openDuty: () => {
        if (csRef.current.committee && !uiRef.current.notice) patch({ drawer: true, settings: false });
      },
      closeDuty: () => patch({ drawer: false }),
      dismissNotice: (e) => {
        e.stopPropagation();
        patch({ notice: false });
      },
      openDutyFromNotice: (e) => {
        e.stopPropagation();
        setUi((u) => ({ ...u, notice: false, drawer: true, settings: false }));
      },
      setName: (v) => patch({ pName: v }),
      setBio: (v) => patch({ pBio: v }),
      publish,

      // --- profile editing
      // Always from what the board holds, never from a local memory of it. The
      // engine sets its own profile and `hasPublishedProfile` from the same
      // record, so a draft opened here is either the published version or the
      // empty one of somebody who has never published.
      openEdit: () =>
        setUi((u) => ({
          ...u,
          editOpen: true,
          edit: draftFrom(csRef.current.profile),
          settings: false,
          drawer: false,
          pickOpen: false,
          // Nothing carried in from the last time this was open. A refusal
          // about room that no longer exists would be a stale complaint about
          // a gallery that has since changed.
          photoMsg: '',
          dragOver: false,
          photoBusy: false,
        })),
      closeEdit: () => {
        dropCrop();
        patch({ editOpen: false, pickOpen: false, edit: null, photoMsg: '', dragOver: false });
      },
      setEdit: (p: Partial<Draft>) =>
        setUi((u) => (u.edit ? { ...u, edit: { ...u.edit, ...p } } : u)),
      chooseFile,
      setDragOver: (on) => setUi((u) => (u.dragOver === on ? u : { ...u, dragOver: on })),
      setCrop: (part, value) => {
        const c = cropRef.current;
        if (!c) return;
        const next = { ...c, [part]: value };
        cropRef.current = next;
        setCrop(next);
      },
      cancelCrop: () => {
        dropCrop();
        patch({ photoMsg: '' });
      },
      commitCrop,
      // "Leave out", not "delete". Nothing is removed from anywhere: the next
      // post simply does not list it, and every version that did stays on the
      // board.
      dropPhoto: (i) =>
        setUi((u) =>
          u.edit
            ? {
                ...u,
                // Leaving one out is how room is made, so any refusal about
                // room is out of date the moment it happens.
                photoMsg: '',
                edit: { ...u.edit, photos: u.edit.photos.filter((_, k) => k !== i) },
              }
            : u,
        ),
      movePhoto: (i, by) =>
        setUi((u) => {
          if (!u.edit) return u;
          const photos = u.edit.photos.slice();
          const j = i + by;
          if (j < 0 || j >= photos.length) return u;
          [photos[i], photos[j]] = [photos[j], photos[i]];
          return { ...u, edit: { ...u.edit, photos } };
        }),
      openPick: () => patch({ pickOpen: true }),
      closePick: () => patch({ pickOpen: false }),
      setPickCat: (cat) => patch({ pickCat: cat }),
      addPrompt: (id) =>
        setUi((u) =>
          u.edit && u.edit.prompts.length < LIMITS.prompts && !u.edit.prompts.some((q) => q.id === id)
            ? { ...u, edit: { ...u.edit, prompts: u.edit.prompts.concat([{ id, answer: '' }]) }, pickOpen: false }
            : u,
        ),
      setAnswer: (i, answer) =>
        setUi((u) =>
          u.edit
            ? {
                ...u,
                edit: { ...u.edit, prompts: u.edit.prompts.map((q, k) => (k === i ? { ...q, answer } : q)) },
              }
            : u,
        ),
      dropPrompt: (i) =>
        setUi((u) =>
          u.edit ? { ...u, edit: { ...u.edit, prompts: u.edit.prompts.filter((_, k) => k !== i) } } : u,
        ),
      saveProfile,

      // Releases the card the last decision pinned, so the queue moves on.
      nextPerson: () => patch({ currentId: null }),

      openRecord: (seq: number) => {
        setRecHex(null);
        patch({ recSeq: seq });
        // Asked for once, on open. The worker answers from what it already
        // holds; nothing here goes back to the board.
        void client.recordBytes(seq).then((hex) => {
          if (uiRef.current.recSeq === seq) setRecHex(hex);
        });
      },
      closeRecord: () => {
        setRecHex(null);
        patch({ recSeq: null });
      },

      setDob: (part, value) => {
        const digits = value.replace(/[^0-9]/g, '');
        patch(
          part === 'D'
            ? { dobD: digits.slice(0, 2) }
            : part === 'M'
              ? { dobM: digits.slice(0, 2) }
              : { dobY: digits.slice(0, 4) },
        );
      },
      touchDob: () => patch({ dobTouched: true }),
      reset: doReset,

      // --- identity, backup, restore
      createIdentity: () => {
        if (awaiting.current !== null || csRef.current.ready) return;
        awaiting.current = 'create';
        adopted.current = null;
        void client.start(location.origin, boardConfig(), paillierBits());
      },
      goRestore: () => setUi((u) => ({ ...u, step: 'restore', importMsg: '', restoreMsg: '' })),
      backToGate: () => setUi((u) => ({ ...u, step: null, importMsg: '', restoreMsg: '' })),
      backToPhrase: () => step(null),
      toVerify: () =>
        setUi((u) => ({
          ...u,
          step: 'verify',
          vIn: ['', '', ''],
          // Chosen on the way in rather than at creation: a reload of this flow
          // loses them, and three fields with no positions cannot be satisfied.
          vSlots: u.vSlots.length === 3 ? u.vSlots : pickSlots(),
        })),
      requestPhrase: () => {
        if (wordsRef.current || !csRef.current.ready) return;
        client.revealPhrase().then(setWords, () => {
          /* the engine is not up yet; the screen asks again when it is */
        });
      },
      skipBackup: () => {
        const id = csRef.current.userId;
        if (id) record(id, 'skipped');
        // The phrase stays reachable under Identity; what is dropped here is the
        // copy this screen was holding.
        setWords(null);
        setUi((u) => ({ ...u, step: null }));
      },
      markBackedUp: markBackedUpNow,
      copyPhrase: () => {
        const w = wordsRef.current;
        if (!w) return;
        try {
          void navigator.clipboard.writeText(w.join(' '));
        } catch {
          /* no clipboard; the words are on screen either way */
        }
        patch({ copied: true });
        if (copyTimer.current !== null) window.clearTimeout(copyTimer.current);
        copyTimer.current = window.setTimeout(() => {
          copyTimer.current = null;
          patch({ copied: false });
        }, 2200);
      },
      onVerify: (slot, value) =>
        setUi((u) => {
          const vIn = u.vIn.slice();
          vIn[slot] = value.toLowerCase().replace(/[^a-z]/g, '');
          return { ...u, vIn };
        }),
      onWord: (i, value) =>
        setUi((u) => {
          const rw = u.rw.slice();
          rw[i] = value.toLowerCase().replace(/[^a-z]/g, '');
          return { ...u, rw, rwFocus: i, restoreMsg: '' };
        }),
      focusWord: (i) => patch({ rwFocus: i }),
      blurWord: (i) => {
        if (blurTimer.current !== null) window.clearTimeout(blurTimer.current);
        blurTimer.current = window.setTimeout(() => {
          blurTimer.current = null;
          setUi((u) => (u.rwFocus === i ? { ...u, rwFocus: null } : u));
        }, 160);
      },
      pickWord: (i, word) => {
        setUi((u) => {
          const rw = u.rw.slice();
          rw[i] = word;
          return { ...u, rw, rwFocus: null, restoreMsg: '' };
        });
        document.getElementById('rw-' + (i + 1))?.focus();
      },
      onWordKey: (i, e) => {
        if (e.key !== ' ' && e.key !== 'Enter' && e.key !== 'Tab') return;
        const current = uiRef.current.rw[i];
        const cands = candidates(current);
        if (e.key !== 'Tab') e.preventDefault();
        if (cands.length && !isWord(current)) {
          act.pickWord(i, cands[0]);
        } else if (e.key !== 'Tab') {
          document.getElementById('rw-' + (i + 1))?.focus();
        }
      },
      onPasteWords: (e) => {
        const txt = e.clipboardData?.getData('text') ?? '';
        const parts = txt.trim().toLowerCase().split(/[^a-z]+/).filter(Boolean);
        if (parts.length < 6) return;
        e.preventDefault();
        const rw = new Array(PHRASE_WORDS).fill('');
        for (let k = 0; k < PHRASE_WORDS; k++) rw[k] = parts[k] || '';
        setUi((u) => ({ ...u, rw, rwFocus: null, restoreMsg: '' }));
      },
      doRestore: () => {
        const u = uiRef.current;
        if (awaiting.current !== null) return;
        if (u.rw.filter(Boolean).length !== PHRASE_WORDS) return;
        // The same check the screen has been showing all along. A phrase that
        // does not check out is not a failed attempt at this one -- it is a
        // different identity, and adopting it would be the wrong thing.
        if (!checkPhrase(u.rw.join(' ')).ok) return;
        awaiting.current = 'restore';
        adopted.current = 'phrase';
        setRestorePending(true);
        const phrase = u.rw.join(' ');
        void clearIdentity().then(() => {
          setBackup(null);
          void client.restore(phrase, location.origin, boardConfig(), paillierBits());
        });
      },
      onImportFile: importFile,
      openSettings: () => patch({ settings: true, drawer: false, reveal: false, resetArmed: false, importMsg: '' }),
      closeSettings: () => {
        setWords(null);
        patch({ settings: false, reveal: false, resetArmed: false });
      },
      doReveal: () => {
        client
          .revealPhrase()
          .then((w) => {
            setWords(w);
            patch({ reveal: true });
          })
          .catch(() => {
            /* the engine is not up; the button simply does nothing */
          });
      },
      doHide: () => {
        setWords(null);
        patch({ reveal: false });
      },
      exportKeystore: () => {
        void client.exportKeystore().then((json) => {
          if (!json) return;
          const url = URL.createObjectURL(new Blob([json], { type: 'application/json' }));
          const a = document.createElement('a');
          a.href = url;
          a.download = 'private-match-keystore.json';
          document.body.appendChild(a);
          a.click();
          document.body.removeChild(a);
          window.setTimeout(() => URL.revokeObjectURL(url), 3000);
          patch({ exported: true });
          window.setTimeout(() => patch({ exported: false }), 2400);
        });
      },
      armReset: () => patch({ resetArmed: true }),
      cancelReset: () => patch({ resetArmed: false }),
      doReset,
    }),
    [
      chooseFile,
      client,
      commitCrop,
      decide,
      doReset,
      dropCrop,
      holdEnd,
      importFile,
      markBackedUpNow,
      patch,
      publish,
      publishableAge,
      record,
      saveProfile,
      startHold,
      step,
    ],
  );

  const v = useMemo(
    () =>
      derive(
        {
          client: cs,
          ui,
          crop,
          kgElapsed,
          modulusBits,
          arrivals: arrivals.current,
          hasIdentity,
          caughtUp,
          backup: backupState,
          words,
          restored,
          restorePending,
          recHex,
        },
        DESIGN,
        act,
      ),
    [
      act,
      backupState,
      caughtUp,
      crop,
      cs,
      hasIdentity,
      kgElapsed,
      modulusBits,
      restorePending,
      restored,
      ui,
      words,
    ],
  );

  // -------------------------------------------------------------------- render

  return (
    <div
      style={{
        minHeight: '100vh',
        display: 'flex',
        background: '#F5F2EC',
        fontFamily: SANS,
        color: '#221F1B',
        fontSize: '14px',
        lineHeight: 1.5,
      }}
    >
      <div
        style={{
          width: '236px',
          flex: '0 0 236px',
          background: '#EAE5DB',
          borderRight: '1px solid #D9D2C5',
          display: 'flex',
          flexDirection: 'column',
          height: '100vh',
          overflowY: 'auto',
          position: 'sticky',
          top: 0,
        }}
      >
        <div style={{ flex: '0 0 auto', padding: '18px 20px 15px', borderBottom: '1px solid #D9D2C5' }}>
          <div style={{ fontFamily: MONO, fontSize: '10.5px', letterSpacing: '.16em', color: '#8B8375' }}>
            RENDEZVOUS
          </div>
          <div
            style={{
              fontFamily: SERIF,
              fontSize: '19px',
              lineHeight: 1.25,
              marginTop: '5px',
              color: '#221F1B',
            }}
          >
            {'Mutual yes, or nothing at all.'}
          </div>
        </div>

        <Hov
          onClick={v.openSettings}
          style={{
            flex: '0 0 auto',
            padding: '13px 20px',
            borderBottom: '1px solid #D9D2C5',
            cursor: 'pointer',
          }}
          hover={{ background: '#E4DED2' }}
        >
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px' }}>
            <span style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.14em', color: '#8B8375' }}>
              THIS DEVICE
            </span>
            <span style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.08em', color: '#1F6F63' }}>
              IDENTITY →
            </span>
          </div>
          <div
            style={{
              fontFamily: MONO,
              fontSize: '12px',
              color: '#544D42',
              marginTop: '6px',
              wordBreak: 'break-all',
            }}
          >
            {v.idShort}
          </div>
          {v.notBackedUp && (
            <div style={{ display: 'flex', alignItems: 'center', gap: '6px', marginTop: '6px' }}>
              <span
                style={{
                  width: '6px',
                  height: '6px',
                  borderRadius: '50%',
                  flex: '0 0 6px',
                  background: '#C8843A',
                }}
              />
              <span style={{ fontSize: '11.5px', color: '#8A5A20' }}>recovery phrase not saved</span>
            </div>
          )}
          {v.backedUp && (
            <div style={{ fontSize: '11.5px', color: '#8B8375', marginTop: '4px' }}>
              one local secret · no password
            </div>
          )}
        </Hov>

        <div
          style={{
            flex: '0 0 auto',
            padding: '10px 12px',
            display: 'flex',
            flexDirection: 'column',
            gap: '2px',
          }}
        >
          {v.navItems.map((item) => (
            <Hov
              key={item.key}
              onClick={item.go}
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: '8px',
                padding: '9px 10px',
                borderRadius: '3px',
                cursor: 'pointer',
                background: item.bg,
                color: item.fg,
              }}
              hover={{ background: '#E0DACE' }}
            >
              <span style={{ fontSize: '13.5px', fontWeight: 500 }}>{item.label}</span>
              <span style={{ fontFamily: MONO, fontSize: '11px', color: item.badgeFg }}>{item.badge}</span>
            </Hov>
          ))}
        </div>

        {/* Same footprint whether or not this device is serving. */}
        <div
          style={{
            flex: '0 0 auto',
            margin: '2px 12px 0',
            padding: '11px 10px 12px',
            borderTop: '1px solid #D9D2C5',
          }}
        >
          <div style={{ display: 'flex', alignItems: 'baseline', justifyContent: 'space-between' }}>
            <span style={{ fontFamily: MONO, fontSize: '10px', letterSpacing: '.13em', color: '#8B8375' }}>
              CHAIN
            </span>
            <span style={{ fontFamily: MONO, fontSize: '16px', fontWeight: 500 }}>{v.chainLen}</span>
          </div>
          <div style={{ display: 'flex', alignItems: 'center', gap: '6px', marginTop: '5px' }}>
            <div
              style={{
                width: '7px',
                height: '7px',
                borderRadius: '50%',
                flex: '0 0 7px',
                background: v.chainPip,
              }}
            />
            <span style={{ fontSize: '11.5px', color: v.chainPipFg, fontWeight: 500 }}>
              {v.chainPipLabel}
            </span>
          </div>
        </div>

        <DutyCard v={v} />
      </div>

      <div style={{ flex: 1, minWidth: 0, height: '100vh', overflow: 'auto' }}>
        {v.hasError && (
          <div style={{ background: '#B3251C', color: '#FFF', padding: '10px 36px', fontSize: '13px' }}>
            {v.errorText}
          </div>
        )}

        {/* Above whichever screen is open, because the re-send is not about any
            one of them. Informational colouring, not the error band above. */}
        {v.resentToast && (
          <div
            style={{
              borderBottom: '1px solid rgba(31,111,99,.30)',
              background: 'rgba(31,111,99,.06)',
              color: '#1E5A51',
              padding: '10px 36px',
              fontSize: '13px',
              lineHeight: 1.5,
              animation: 'noticeIn 240ms ease-out',
            }}
          >
            <strong style={{ fontWeight: 600 }}>{v.resentLead}</strong> {v.resentLine}
          </div>
        )}

        {v.isProfile && <YourProfile v={v} />}
        {v.isDiscover && <Discover v={v} />}
        {v.isMatches && <Matches v={v} />}
        {v.isBoard && <BulletinBoard v={v} />}
      </div>

      {v.drawerOpen && <DutyDrawer v={v} />}
      {v.settingsOpen && <SettingsDrawer v={v} />}

      {v.isLoading && <Loading />}
      {v.isGate && <Gate v={v} />}
      {v.isPhrase && <Phrase v={v} />}
      {v.isVerify && <Verify v={v} />}
      {v.isRestore && <Restore v={v} />}
      {v.isSetup && <FirstRun v={v} />}

      {v.editOpen && <EditProfile v={v} />}
      {/* Above the editor it belongs to, and below the record inspector. */}
      {v.cropOpen && <PhotoCropper v={v} />}
      {v.recOpen && <RecordInspector v={v} />}
    </div>
  );
}
