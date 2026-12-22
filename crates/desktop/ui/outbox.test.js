// Tests of the outbox the page takes from Rust: `node --test crates/desktop/ui/outbox.test.js`.

import { test } from "node:test";
import assert from "node:assert/strict";
import { letters, Outbox } from "./outbox.js";

// What `output_keeps_its_order_and_only_the_last_list_goes` in outbox.rs expects Rust to write.
function fromRust() {
  const text = (words) => [...new TextEncoder().encode(words)];
  return new Uint8Array([0, 7, 0, 0, 0, 3, 0, 0, 0, ...text("abc"), 0, 44, 1, 0, 0, 1, 0, 0, 0, ...text("d"), 1, 3, 0, 0, 0, ...text("[2]")]).buffer;
}

const decoded = (bytes) => new TextDecoder().decode(bytes);

test("the letters are read as Rust writes them, in order", () => {
  const found = letters(fromRust());
  assert.deepEqual(
    found.map((letter) => ("sessions" in letter ? letter.sessions : [letter.output, decoded(letter.bytes)])),
    [[7, "abc"], [300, "d"], [2]],
  );
  assert.deepEqual(letters(new ArrayBuffer(0)), []);
  assert.deepEqual(letters([...new Uint8Array(fromRust())]).length, 3);
  assert.throws(() => letters(new Uint8Array([9]).buffer), /unknown letter 9/);
});

test("each terminal gets its own output, a closed one nothing", async () => {
  const seen = [];
  const outbox = new Outbox(async () => fromRust(), (sessions) => seen.push(["sessions", sessions]));
  for (let number = 1; number < 7; number += 1) outbox.open(() => seen.push(["unexpected", number]));
  const seven = outbox.open((bytes) => seen.push(["seven", decoded(bytes)]));
  assert.equal(seven, 7);
  outbox.close(seven);
  await outbox.collect();
  assert.deepEqual(seen, [["sessions", [2]]]);
});

test("a ring while taking takes once more after", async () => {
  let release;
  let takes = 0;
  const outbox = new Outbox(
    () => {
      takes += 1;
      return takes === 1 ? new Promise((resolve) => (release = resolve)) : Promise.resolve(new ArrayBuffer(0));
    },
    () => {},
  );
  const first = outbox.collect();
  const second = outbox.collect();
  release(new ArrayBuffer(0));
  await second;
  assert.equal(takes, 2, "the second call resolves once what it asked for is taken");
  await first;
});

test("a failed take is tried again", async () => {
  let takes = 0;
  const original = console.error;
  console.error = () => {};
  const outbox = new Outbox(
    async () => {
      takes += 1;
      if (takes === 1) throw new Error("page not ready");
      return new ArrayBuffer(0);
    },
    () => {},
    1,
  );
  await outbox.collect();
  await new Promise((resolve) => setTimeout(resolve, 20));
  console.error = original;
  assert.equal(takes, 2);
});

test("a change of ui.json is handed on, as Rust writes it", async () => {
  // What `a_change_of_the_ui_file_goes_once_after_the_rest` in outbox.rs expects Rust to write.
  const taken = new Uint8Array([1, 2, 0, 0, 0, ...new TextEncoder().encode("[]"), 2]).buffer;
  assert.deepEqual(letters(taken), [{ sessions: [] }, { ui: true }]);
  const seen = [];
  const outbox = new Outbox(async () => taken, (sessions) => seen.push(sessions), 1000, () => seen.push("ui"));
  await outbox.collect();
  assert.deepEqual(seen, [[], "ui"]);
});

// `hide` calls answered by hand: `answers[n]()` ends the nth, `asked` what each was given.
function heldHides() {
  const asked = [];
  const answers = [];
  const hide = (numbers) => {
    asked.push(numbers);
    return new Promise((resolve, reject) => answers.push({ resolve, reject }));
  };
  return { asked, answers, hide };
}

const settled = () => new Promise((resolve) => setTimeout(resolve, 5));

test("Rust is told the hidden terminals once, one call at a time, the last list winning", async () => {
  const { asked, answers, hide } = heldHides();
  const outbox = new Outbox(async () => new ArrayBuffer(0), () => {}, 1, () => {}, hide);
  const [one, two] = [outbox.open(() => {}), outbox.open(() => {})];
  outbox.setHidden([]);
  assert.deepEqual(asked, [[]], "told even with none: Rust may hold those of the page before");
  outbox.setHidden([one, two]);
  outbox.setHidden([two]);
  assert.equal(asked.length, 1, "the first call is not answered yet");
  answers[0].resolve();
  await settled();
  assert.deepEqual(asked, [[], [two]]);
  answers[1].resolve();
  await settled();
  outbox.setHidden([two]);
  assert.equal(asked.length, 2, "nothing new to tell");
  outbox.close(one);
  assert.equal(asked.length, 2, "it was not hidden");
  outbox.close(two);
  assert.deepEqual(asked[2], [], "a closed terminal leaves the hidden ones");
});

test("hidden terminals not told are told again", async () => {
  const { asked, answers, hide } = heldHides();
  const original = console.error;
  console.error = () => {};
  const outbox = new Outbox(async () => new ArrayBuffer(0), () => {}, 1, () => {}, hide);
  const one = outbox.open(() => {});
  outbox.setHidden([one]);
  answers[0].reject(new Error("not now"));
  await new Promise((resolve) => setTimeout(resolve, 20));
  console.error = original;
  assert.deepEqual(asked, [[one], [one]]);
});
