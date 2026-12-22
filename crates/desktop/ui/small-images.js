// The small images that stand for the kept files, in the artifacts window and in the overview. The
// page shows a reduced copy, never the file: a list of screenshots read whole keeps hundreds of
// megabytes in memory, decoded, for boxes of a few dozen pixels.

import { reduce } from "./image-reducer.js";

// How many are made at once: a large image takes tens of megabytes while it is reduced.
export const AT_ONCE = 2;
// The workers are kept this long after the last image: each one takes a few megabytes.
const IDLE_MS = 3000;

// The workers that reduce the images, started when one is needed and stopped once idle.
class Reducers {
  constructor() {
    this.idle = [];
    this.stop = null;
  }

  async shrink(blob) {
    if (typeof Worker === "undefined" || typeof OffscreenCanvas === "undefined") return reduce(blob);
    clearTimeout(this.stop);
    const worker = this.idle.pop() ?? new Worker(new URL("./image-reducer-worker.js", import.meta.url), { type: "module" });
    const copy = await new Promise((done) => {
      worker.onmessage = ({ data }) => done(data);
      worker.onerror = () => done(undefined);
      worker.postMessage(blob);
    });
    // It could not start, and would never answer: the page does the work.
    if (copy === undefined) {
      worker.terminate();
      return reduce(blob);
    }
    this.idle.push(worker);
    clearTimeout(this.stop);
    this.stop = setTimeout(() => this.idle.splice(0).forEach((one) => one.terminate()), IDLE_MS);
    if (copy === null) throw new Error("the image could not be reduced");
    return copy;
  }
}

const reducers = new Reducers();

export class SmallImages {
  // `shrink(blob)` gives the reduced copy of an image.
  constructor(shrink = (blob) => reducers.shrink(blob)) {
    this.shrink = shrink;
    this.kept = new Map();
    // Those not started yet, in the order they were asked for: first the ones in view, then the
    // ones made ahead.
    this.inView = [];
    this.ahead = [];
    this.making = 0;
  }

  // The address of the small image of a file of this `type`, or null when it cannot be read.
  // `read()` gives its bytes: called once, for as long as the image is kept under `key`.
  address(key, type, read) {
    const entry = this.entry(key, type, read, this.inView);
    // Made ahead, and now in view: before the others.
    const at = this.ahead.indexOf(entry);
    if (at >= 0) this.inView.push(...this.ahead.splice(at, 1));
    this.next();
    return entry.url;
  }

  // Makes an image nobody looks at yet, once those in view are done: a jump in the list finds it ready.
  prepare(key, type, read) {
    this.entry(key, type, read, this.ahead);
    this.next();
  }

  entry(key, type, read, queue) {
    if (!this.kept.has(key)) {
      const entry = { dropped: false };
      entry.url = new Promise((done) => (entry.start = () => this.make(entry, type, read).then(done)));
      this.kept.set(key, entry);
      queue.push(entry);
    }
    return this.kept.get(key);
  }

  next() {
    while (this.making < AT_ONCE) {
      const entry = this.inView.shift() ?? this.ahead.shift();
      if (!entry) return;
      this.making += 1;
      entry.start().then(() => {
        this.making -= 1;
        this.next();
      });
    }
  }

  // Never fails: the next one waits for it.
  async make(entry, type, read) {
    if (entry.dropped) return null;
    try {
      const file = new Blob([new Uint8Array(await read())], { type });
      const copy = await this.shrink(file);
      return entry.dropped ? null : URL.createObjectURL(copy);
    } catch {
      return null;
    }
  }

  // Lets go of every image but those of `keys`.
  keepOnly(keys = new Set()) {
    for (const [key, entry] of this.kept) if (!keys.has(key)) this.drop(key, entry);
  }

  // Nobody looks any more: those made ahead and not started are left out.
  stopAhead() {
    const waiting = new Set(this.ahead);
    for (const [key, entry] of this.kept) if (waiting.has(entry)) this.drop(key, entry);
  }

  drop(key, entry) {
    this.kept.delete(key);
    entry.dropped = true;
    entry.url.then((url) => url && URL.revokeObjectURL(url));
  }
}
