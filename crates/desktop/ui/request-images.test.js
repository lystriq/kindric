// Tests of the images of a `kindric ask`: `node --test crates/desktop/ui/request-images.test.js`.

import { afterEach, beforeEach, test } from "node:test";
import assert from "node:assert/strict";
import { RequestImages } from "./request-images.js";

const settled = () => new Promise((done) => setImmediate(done));
const { createObjectURL, revokeObjectURL } = URL;
let live;

beforeEach(() => {
  live = new Set();
  let made = 0;
  URL.createObjectURL = () => {
    made += 1;
    live.add(`blob:${made}`);
    return `blob:${made}`;
  };
  URL.revokeObjectURL = (url) => live.delete(url);
  globalThis.document = { createElement: () => ({}) };
});

afterEach(() => {
  Object.assign(URL, { createObjectURL, revokeObjectURL });
  delete globalThis.document;
});

test("an image is read once, and its node stays the same across the draws", async () => {
  const reads = [];
  const images = new RequestImages(async (request, name) => reads.push(name) && [1], () => "image/png");
  const node = images.node({ id: "1-2" }, "1-2.1.png", "Left");
  assert.equal(node.alt, "Left");
  await settled();
  assert.equal(images.node({ id: "1-2" }, "1-2.1.png", "Left"), node);
  assert.deepEqual([reads, node.src], [["1-2.1.png"], "blob:1"]);
});

test("the images of a request that is gone are let go, even while they are read", async () => {
  let give;
  const images = new RequestImages((request) => (request.id === "slow" ? new Promise((done) => (give = done)) : [1]), () => "image/png");
  images.node({ id: "a" }, "a.0.png", "");
  images.node({ id: "b" }, "b.0.png", "");
  const slow = images.node({ id: "slow" }, "slow.0.png", "");
  await settled();
  assert.equal(live.size, 2);
  images.keepOnly(new Set(["b"]));
  assert.equal(live.size, 1);
  give([1]);
  await settled();
  assert.deepEqual([live.size, slow.src], [1, undefined]);
});

test("an image that cannot be read says why", async () => {
  const images = new RequestImages(async () => Promise.reject("cannot read it"), () => "");
  const node = images.node({ id: "a" }, "a.0.png", "Left");
  await settled();
  assert.equal(node.alt, "image not shown: cannot read it");
});
