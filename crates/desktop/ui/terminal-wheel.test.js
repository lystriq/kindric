// Tests of the wheel over a terminal: `node --test crates/desktop/ui/terminal-wheel.test.js`.

import { test } from "node:test";
import assert from "node:assert/strict";
import { sidewaysColumns, watchWheel } from "./terminal-wheel.js";

const wheel = (fields) => ({ deltaX: 0, deltaY: 0, deltaMode: 0, shiftKey: false, ctrlKey: false, clientX: 100, clientY: 50, ...fields });

// 100 columns of 8 pixels, 30 rows of 16, 20 pixels from the left and 10 from the top.
function openTerminal(mouseTrackingMode) {
  const sent = [];
  let listener = null;
  const screen = { getBoundingClientRect: () => ({ left: 20, top: 10, width: 800, height: 480 }) };
  watchWheel({
    cols: 100,
    rows: 30,
    modes: { mouseTrackingMode },
    element: { querySelector: () => screen, addEventListener: (_type, added) => (listener = added) },
    _core: { coreMouseService: { triggerMouseEvent: (event) => sent.push(event) } },
  });
  const turn = (fields) => {
    let taken = 0;
    listener({ ...wheel(fields), preventDefault: () => (taken += 1), stopPropagation: () => (taken += 1) });
    return taken === 2;
  };
  return { sent, turn };
}

test("a wheel goes sideways by its own direction, or with Shift", () => {
  assert.equal(sidewaysColumns(wheel({ deltaX: 24, deltaY: 5 }), 8, 100), 3);
  assert.equal(sidewaysColumns(wheel({ deltaX: 5, deltaY: 24 }), 8, 100), 0);
  assert.equal(sidewaysColumns(wheel({ deltaY: -24, shiftKey: true }), 8, 100), -3);
  assert.equal(sidewaysColumns(wheel({ deltaX: -2, deltaMode: 1 }), 8, 100), -2);
  assert.equal(sidewaysColumns(wheel({ deltaX: 1, deltaMode: 2 }), 8, 100), 100);
  // A terminal not laid out yet.
  assert.equal(sidewaysColumns(wheel({ deltaX: 24 }), 0, 100), 0);
});

test("the program gets one wheel per column, under the pointer", () => {
  const { sent, turn } = openTerminal("any");
  assert.equal(turn({ deltaX: 16 }), true);
  assert.deepEqual(sent.map(({ col, row, button, action }) => [col, row, button, action]), [[10, 2, 4, 3], [10, 2, 4, 3]]);
  turn({ deltaX: -8 });
  assert.equal(sent.at(-1).action, 2);
  turn({ deltaX: 8, clientX: 5000, clientY: -5 });
  assert.deepEqual([sent.at(-1).col, sent.at(-1).row], [99, 0]);
});

test("the small steps of a touchpad add up, and start again the other way", () => {
  const { sent, turn } = openTerminal("vt200");
  turn({ deltaX: 5 });
  assert.equal(sent.length, 0);
  turn({ deltaX: 5 });
  assert.equal(sent.length, 1);
  turn({ deltaX: 5 });
  turn({ deltaX: -5 });
  assert.equal(sent.length, 1);
  turn({ deltaX: -5 });
  assert.equal(sent.at(-1).action, 2);
});

test("up and down, and a program that does not follow the mouse, are left to xterm.js", () => {
  const followed = openTerminal("any");
  assert.equal(followed.turn({ deltaY: 30, deltaX: 3 }), false);
  const ignored = openTerminal("none");
  assert.equal(ignored.turn({ deltaX: 30 }), false);
  assert.equal(followed.sent.length + ignored.sent.length, 0);
});

test("a pinch does nothing in a terminal", () => {
  const { sent, turn } = openTerminal("any");
  assert.equal(turn({ deltaY: 30, ctrlKey: true }), true);
  assert.equal(sent.length, 0);
});
