/**
 * Mount, and start the client only if there is something to start.
 *
 * Whether an identity exists has to be settled before the first render: calling
 * `start()` with nothing stored generates a key and posts its registration, and
 * somebody arriving to restore a phrase would then be looking at a device that
 * had already become a different person.
 *
 * Committee duty, when it comes, is layered on top of ordinary use. There is no
 * way to ask for it here or anywhere else: sortition draws, and the engine acts
 * on the draw.
 */

import { createRoot } from "react-dom/client";
import App from "./App";
import { bootstrap, loadBackupState, startExisting } from "./boot";
import type { BackupRecord } from "./boot";
import { Client } from "./client";

const client = new Client();
(window as any).client = client;

const root = document.getElementById("root")!;

// The three facts the first screen is derived from. Two of them are read here,
// before anything paints, so a reload lands where it left off rather than
// wherever a half-remembered sequence points; the third comes off the board.
let hasIdentity: boolean;
let backupRecord: BackupRecord | null;
try {
  [, hasIdentity, backupRecord] = await Promise.all([
    bootstrap(),
    Client.hasIdentity(),
    loadBackupState(),
  ]);
} catch (e) {
  // `bootstrap` asserts the word list is whole. That failing is a build fault,
  // not a runtime condition the interface has a state for -- so it stops here,
  // visibly, rather than letting the app run until the first restore fails and
  // looks like something else.
  root.textContent = `Startup check failed: ${e instanceof Error ? e.message : String(e)}`;
  root.setAttribute(
    "style",
    "font:14px ui-monospace,monospace;padding:2rem;color:#8E1B14",
  );
  throw e;
}

createRoot(root).render(
  <App client={client} hasIdentity={hasIdentity} backupRecord={backupRecord} />,
);

if (hasIdentity) startExisting(client);
