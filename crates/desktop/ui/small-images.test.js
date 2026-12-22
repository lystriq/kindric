// Tests of the small images of the kept files: `node --test crates/desktop/ui/small-images.test.js`.

import { test } from "node:test";
import assert from "node:assert/strict";
import { reduced } from "./image-reducer.js";
import { AT_ONCE, SmallImages } from "./small-images.js";

test("a screenshot is reduced to what a box shows of it, dense screens included", () => {
  assert.deepEqual(reduced({ width: 2880, height: 1920 }).to, { width: 144, height: 96 });
  assert.deepEqual(reduced({ width: 1600, height: 1200 }).to, { width: 144, height: 108 });
});

test("a very long image keeps the middle its box shows, not its whole length", () => {
  const { from, to } = reduced({ width: 1000, height: 20000 });
  assert.deepEqual(from, { x: 0, y: 9500, width: 1000, height: 1000 });
  assert.deepEqual(to, { width: 144, height: 144 });
  assert.deepEqual(reduced({ width: 20000, height: 1000 }).from, { x: 9250, y: 0, width: 1500, height: 1000 });
});

test("a small image is not made larger", () => {
  assert.deepEqual(reduced({ width: 30, height: 20 }).to, { width: 30, height: 20 });
});

// The addresses given and let go of while `run` goes on.
async function addresses(run) {
  const { createObjectURL, revokeObjectURL } = URL;
  const living = new Map();
  let count = 0;
  URL.createObjectURL = (blob) => {
    const url = `blob:${(count += 1)}`;
    living.set(url, blob);
    return url;
  };
  URL.revokeObjectURL = (url) => living.delete(url);
  try {
    await run(living);
  } finally {
    Object.assign(URL, { createObjectURL, revokeObjectURL });
  }
}

const settled = () => new Promise((done) => setImmediate(done));
const small = async () => new Blob(["small"], { type: "image/png" });

test("the page keeps the reduced copy, not the file, and reads it once", () =>
  addresses(async (living) => {
    const images = new SmallImages(small);
    let read = 0;
    const file = async () => (read++, new Uint8Array(5000));
    const url = await images.address("a.png", "image/png", file);
    assert.equal(await images.address("a.png", "image/png", file), url);
    assert.equal(read, 1);
    assert.deepEqual([...living.values()].map((blob) => blob.size), [5]);
  }));

test("a few images are read and reduced at once, not all of them", () =>
  addresses(async () => {
    let busy = 0;
    let most = 0;
    const images = new SmallImages(async () => {
      await settled();
      busy -= 1;
      return small();
    });
    const file = async () => {
      busy += 1;
      most = Math.max(most, busy);
      return [1];
    };
    await Promise.all([..."abcdefghij"].map((key) => images.address(key, "image/png", file)));
    assert.equal(most, AT_ONCE);
  }));

test("an image that cannot be read gives null and does not stop the next one", () =>
  addresses(async () => {
    const images = new SmallImages(small);
    const broken = images.address("gone.png", "image/png", () => Promise.reject(new Error("gone")));
    const next = images.address("a.png", "image/png", async () => [1]);
    assert.equal(await broken, null);
    assert.notEqual(await next, null);
  }));

test("letting go of every image, those not read yet included", () =>
  addresses(async (living) => {
    let finish;
    const reduced = new Promise((done) => (finish = done));
    const images = new SmallImages(() => reduced);
    let read = 0;
    const urls = [..."abcdefgh"].map((key) => images.address(key, "image/png", async () => (read++, [1])));
    await settled();
    images.keepOnly();
    finish(new Blob(["small"]));
    assert.deepEqual(await Promise.all(urls), urls.map(() => null));
    assert.equal(read, AT_ONCE, "those that waited are not even read");
    assert.equal(living.size, 0);
  }));

test("an image in view passes before those made ahead", () =>
  addresses(async () => {
    const images = new SmallImages(small);
    const read = [];
    const file = (key) => [key, "image/png", async () => (read.push(key), [1])];
    for (const key of "abcdefgh") images.prepare(...file(key));
    await images.address(...file("h"));
    assert.deepEqual(read.slice(0, AT_ONCE + 1), [..."abcdefgh".slice(0, AT_ONCE), "h"]);
    await Promise.all([..."abcdefgh"].map((key) => images.address(...file(key))));
    assert.equal(read.length, 8, "each one is read once");
  }));

test("once nobody looks, those made ahead and not started are left out, and can be asked for again", () =>
  addresses(async (living) => {
    const images = new SmallImages(small);
    let read = 0;
    const file = (key) => [key, "image/png", async () => (read++, [1])];
    for (const key of "abcdefgh") images.prepare(...file(key));
    images.stopAhead();
    await settled();
    assert.equal(read, AT_ONCE);
    assert.equal(living.size, AT_ONCE);
    assert.notEqual(await images.address(...file("h")), null);
  }));

test("the images still shown stay", () =>
  addresses(async (living) => {
    const images = new SmallImages(small);
    const url = await images.address("a.png", "image/png", async () => [1]);
    await images.address("b.png", "image/png", async () => [1]);
    images.keepOnly(new Set(["a.png"]));
    await settled();
    assert.deepEqual([...living.keys()], [url]);
  }));

test("when the worker cannot start, the page reduces the image itself, and the next ones too", () =>
  addresses(async () => {
    const { Worker, OffscreenCanvas } = globalThis;
    globalThis.OffscreenCanvas = class {};
    globalThis.Worker = class {
      postMessage() {
        setImmediate(() => this.onerror());
      }
      terminate() {}
    };
    try {
      const images = new SmallImages();
      // A gif is kept as it is: nothing here needs a canvas.
      const urls = [..."abc"].map((key) => images.address(key, "image/gif", async () => [1]));
      for (const url of await Promise.all(urls)) assert.notEqual(url, null);
    } finally {
      Object.assign(globalThis, { Worker, OffscreenCanvas });
    }
  }));
