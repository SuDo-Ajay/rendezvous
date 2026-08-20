/**
 * A chosen file, on its way to becoming the bytes inside a post.
 *
 * Everything here happens on this device, and nothing here touches the network.
 * That is the whole point rather than a detail: photos are carried inside the
 * post because a link means a fetch, and a fetch tells whoever serves the image
 * which address looked at which person, and when. Re-encoding here is the other
 * half of the same idea -- what gets published is a WebP this canvas produced,
 * not the file the camera wrote with whatever it happened to record alongside
 * the picture.
 *
 * The DOM lives in here and nowhere else in the photo path. `worker.ts` holds
 * the limits and the arithmetic on a finished data URL; this module is the only
 * thing that needs a canvas, and the worker must never import it.
 */

import { LIMITS, isWebpBase64, photoBytes } from './worker';

/** The largest published size. Smaller crops stay smaller; nothing is upscaled. */
export const MAX_W = 1080;
export const MAX_H = 1350;

/** What the picker gets from a file, before any crop has been chosen. */
export interface Loaded {
  img: HTMLImageElement;
  /** Object URL backing `img`, and what the cropper puts in its own `<img>`. */
  src: string;
  name: string;
  /** The size of the file as chosen. Shown once, to say what re-encoding did. */
  bytes: number;
  /** The largest 4:5 rectangle the image contains: the crop at zoom 1. */
  baseW: number;
  baseH: number;
}

/** A crop, as the sliders have it. */
export interface Frame {
  zoom: number;
  ox: number;
  oy: number;
}

/** A rectangle in source pixels. */
export interface Box {
  sx: number;
  sy: number;
  sw: number;
  sh: number;
}

export type Encoded =
  | { ok: true; url: string; bytes: number; degraded: boolean }
  | { ok: false; reason: string };

/**
 * Decode a file into something a canvas can draw and a preview can show.
 *
 * An `<img>` rather than `createImageBitmap`, because the cropper has to
 * display the very same pixels it is about to publish, and an `ImageBitmap` is
 * not something `src` accepts. Chrome applies EXIF orientation to both, so the
 * preview and the encode agree about which way up a phone photo is.
 */
export function loadImage(file: File): Promise<Loaded> {
  return new Promise((resolve, reject) => {
    const src = URL.createObjectURL(file);
    const img = new Image();
    img.onload = () => {
      if (!img.naturalWidth || !img.naturalHeight) {
        URL.revokeObjectURL(src);
        reject(new Error('no pixels'));
        return;
      }
      // The 4:5 rectangle the image contains, whichever way round it is.
      let baseW = img.naturalWidth;
      let baseH = (baseW * 5) / 4;
      if (baseH > img.naturalHeight) {
        baseH = img.naturalHeight;
        baseW = (baseH * 4) / 5;
      }
      resolve({ img, src, name: file.name, bytes: file.size, baseW, baseH });
    };
    img.onerror = () => {
      URL.revokeObjectURL(src);
      reject(new Error('undecodable'));
    };
    img.src = src;
  });
}

/** Let go of the object URL. Called when a crop is committed or abandoned. */
export function releaseImage(l: Loaded): void {
  URL.revokeObjectURL(l.src);
}

/**
 * The source rectangle the sliders are describing.
 *
 * The preview in `derive` positions the same image with CSS rather than by
 * drawing it, so the two have to agree exactly: what is inside the frame is
 * what gets published, and a preview that was off by a margin would be a lie
 * about the one thing this screen is for.
 */
export function cropBox(l: Loaded, f: Frame): Box {
  const sw = l.baseW / f.zoom;
  const sh = l.baseH / f.zoom;
  return {
    sx: (l.img.naturalWidth - sw) * f.ox,
    sy: (l.img.naturalHeight - sh) * f.oy,
    sw,
    sh,
  };
}

/**
 * The size the crop will actually be published at.
 *
 * "1080x1350 max" and not "always": a crop smaller than the ceiling is
 * published at its own size rather than blown up, which would cost bytes out of
 * the budget and add nothing to the picture. The cropper says which of the two
 * it is going to be, so the number on screen is the number that gets posted.
 */
export function outputSize(box: Box): { w: number; h: number } {
  const w = Math.max(1, Math.min(MAX_W, Math.round(box.sw)));
  return { w, h: Math.max(1, Math.round((w * MAX_H) / MAX_W)) };
}

function toBlob(canvas: HTMLCanvasElement, quality: number): Promise<Blob | null> {
  return new Promise((resolve) => canvas.toBlob(resolve, 'image/webp', quality));
}

function toDataUrl(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const fr = new FileReader();
    fr.onload = () => resolve(String(fr.result));
    fr.onerror = () => reject(new Error('unreadable'));
    fr.readAsDataURL(blob);
  });
}

/** The quality used when there is room, and the floor below which there is no point. */
const BEST = 0.92;
const WORST = 0.05;
const STEPS = 6;

/**
 * Draw the crop and encode it to fit `ceiling` bytes.
 *
 * The search is downward on quality, not a refusal: somebody who has just
 * chosen a photo they like has done nothing wrong, and telling them to go and
 * find a smaller one is asking them to do by hand what a binary search does in
 * a fraction of a second. Refusing is reserved for the case where quality has
 * genuinely run out -- which, at a floor of 0.05 on a 1080x1350 frame, means
 * the budget left is a handful of kilobytes rather than that the photo was big.
 */
export async function encode(l: Loaded, box: Box, ceiling: number): Promise<Encoded> {
  const { w, h } = outputSize(box);
  const canvas = document.createElement('canvas');
  canvas.width = w;
  canvas.height = h;
  const g = canvas.getContext('2d');
  if (!g) return { ok: false, reason: 'This browser would not give the page a canvas to draw on.' };
  g.imageSmoothingEnabled = true;
  g.imageSmoothingQuality = 'high';
  g.drawImage(l.img, box.sx, box.sy, box.sw, box.sh, 0, 0, w, h);

  const best = await toBlob(canvas, BEST);
  // A browser that cannot encode WebP quietly hands back a PNG. The engine
  // checks the container and would refuse the post, so the check happens here
  // instead, where there is still something useful to say.
  if (!best || best.type !== 'image/webp') {
    return { ok: false, reason: 'This browser cannot encode WebP, which is the only format the board carries.' };
  }

  let chosen = best;
  let degraded = false;
  if (best.size > ceiling) {
    const worst = await toBlob(canvas, WORST);
    if (!worst || worst.size > ceiling) {
      return {
        ok: false,
        reason:
          'Even at the lowest quality this photo is ' +
          sizeLabel((worst ?? best).size) +
          ', and only ' +
          sizeLabel(ceiling) +
          ' is left. Leave one of the others out and there will be room.',
      };
    }
    // The highest quality that still fits. `lo` always fits and `hi` never
    // does, so the answer is whatever `lo` has climbed to when they meet.
    let lo = WORST;
    let hi = BEST;
    chosen = worst;
    for (let i = 0; i < STEPS; i++) {
      const mid = (lo + hi) / 2;
      const blob = await toBlob(canvas, mid);
      if (blob && blob.type === 'image/webp' && blob.size <= ceiling) {
        lo = mid;
        chosen = blob;
      } else {
        hi = mid;
      }
    }
    degraded = true;
  }

  const url = await toDataUrl(chosen);
  // Belt and braces, and cheap: the same two checks the engine makes, on the
  // exact string that is about to be handed to it. A publish that fails after
  // somebody has cropped six photos loses the crops.
  if (!isWebpBase64(url)) {
    return { ok: false, reason: 'What came out of the encoder was not a WebP image.' };
  }
  const bytes = photoBytes(url);
  if (bytes > ceiling) {
    return { ok: false, reason: 'The encoded photo is still ' + sizeLabel(bytes) + ', which does not fit.' };
  }
  return { ok: true, url, bytes, degraded };
}

/**
 * Kilobytes until it is worth saying megabytes. The budget is read at a glance.
 *
 * Bytes below a kilobyte rather than a rounded "0 KB", which is the number the
 * refusal would otherwise quote back at somebody as the room they have left.
 */
export function sizeLabel(bytes: number): string {
  if (bytes >= 1024 * 1024) return (bytes / (1024 * 1024)).toFixed(2) + ' MB';
  if (bytes >= 1024) return Math.round(bytes / 1024) + ' KB';
  return Math.round(bytes) + ' B';
}

/** What one more photo may weigh: its own cap, or the rest of the budget. */
export function roomFor(spent: number): number {
  return Math.min(LIMITS.photoBytes, Math.max(0, LIMITS.photosBytes - spent));
}
