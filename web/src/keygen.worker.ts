/**
 * The prime search, and nothing else.
 *
 * Finding two large primes is tens of seconds of solid CPU, and whichever thread
 * runs it is unavailable for that whole time. Running it here rather than on the
 * worker that serves the protocol is what keeps a decision, a profile post or a
 * phrase reveal from sitting in a queue behind it -- under sortition a person is
 * selected at an arbitrary moment, quite possibly mid-decision, and the interface
 * would have no way to explain a minute of nothing happening.
 *
 * It holds no identity and no board connection. The seed it is handed is derived
 * from the device's secret but identifies nothing on its own, so the thread doing
 * the expensive part never has to hold anything worth protecting.
 */

import init, { derivePaillierPrimes } from '../pkg/mm_wasm.js';

export interface KeygenRequest {
  seedHex: string;
  bits: number;
}

export type KeygenReply =
  | { ok: true; pHex: string; qHex: string }
  | { ok: false; error: string };

const reply = (r: KeygenReply) => (self as unknown as Worker).postMessage(r);

self.onmessage = async (ev: MessageEvent<KeygenRequest>) => {
  try {
    await init();
    const out = JSON.parse(derivePaillierPrimes(ev.data.seedHex, ev.data.bits)) as {
      p_hex: string;
      q_hex: string;
    };
    reply({ ok: true, pHex: out.p_hex, qHex: out.q_hex });
  } catch (e) {
    reply({ ok: false, error: e instanceof Error ? e.message : String(e) });
  }
  // One question, one answer. The reply is already queued on the other side, so
  // closing here only discards what this worker would have done next: nothing.
  self.close();
};
