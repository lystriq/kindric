import { test } from "node:test";
import assert from "node:assert/strict";

import { SessionViews, backFromView, followScroll, moved, viewToOpen } from "./session-views.js";

const LOGO = { account: "work", short_id: "1-1" };
const CART = { account: "work", short_id: "2-2" };

test("each session has its own view open, its own views, and finds them back", () => {
  const kept = new SessionViews();
  kept.of(LOGO).name = "artifacts";
  kept.of(LOGO).views.set("artifacts", "the list of logo");
  assert.equal(kept.of(CART).name, "session", "another session is never on the artifacts of this one");
  assert.equal(kept.of(CART).views.size, 0);
  assert.equal(kept.of({ ...LOGO }).name, "artifacts");
  assert.equal(kept.of({ ...LOGO }).views.get("artifacts"), "the list of logo");
  assert.equal(kept.of({ account: "home", short_id: "1-1" }).name, "session", "the same id in another account is another session");
});

test("a session gone lets go of its views", () => {
  const kept = new SessionViews();
  const disposed = [];
  kept.of(LOGO).views.set("files", { dispose: () => disposed.push("files") });
  kept.of(CART).views.set("files", { dispose: () => disposed.push("cart") });
  kept.keepOnly((session) => session.short_id === CART.short_id);
  assert.deepEqual(disposed, ["files"]);
  assert.equal(kept.of(LOGO).views.size, 0);
  assert.equal(kept.of(CART).views.size, 1);
});

test("a view is read again when its stamp changes, not the first time it is told", () => {
  const kept = new SessionViews().of(LOGO);
  assert.equal(moved(kept, "files", "0 idle"), false);
  assert.equal(moved(kept, "files", "0 idle"), false);
  assert.equal(moved(kept, "files", "2 idle"), true);
  assert.equal(moved(kept, "artifacts", "2 idle"), false, "each view has its own");
});

test("a session opens on the view it was left on, except when the user wants the session itself", () => {
  assert.equal(viewToOpen({ fromOverview: false, asks: false, active: false }), null);
  assert.equal(viewToOpen({ fromOverview: true, asks: false, active: false }), "session");
  assert.equal(viewToOpen({ fromOverview: false, asks: true, active: false }), "session");
  assert.equal(viewToOpen({ fromOverview: false, asks: false, active: true }), "session");
});

test("a part scrolled goes back to its place, one that is gone is forgotten", () => {
  let scrolled;
  const list = { scrollLeft: 0, scrollTop: 120 };
  const gone = { scrollLeft: 0, scrollTop: 40 };
  const element = { addEventListener: (_, run) => (scrolled = run), contains: (node) => node === list };
  const restore = followScroll(element);
  scrolled({ target: list });
  scrolled({ target: gone });
  list.scrollTop = 0;
  gone.scrollTop = 0;
  restore();
  assert.equal(list.scrollTop, 120);
  assert.equal(gone.scrollTop, 0);
});

test("Escape alone in a view brings the session back, unless the view used it or keeps it", () => {
  const escape = { key: "Escape", ctrlKey: false, altKey: false, metaKey: false, shiftKey: false, defaultPrevented: false };
  for (const name of ["terminal", "files", "artifacts", "pull"]) assert.equal(backFromView(escape, name, false), true, name);
  assert.equal(backFromView(escape, "session", false), false, "the session has Escape for Claude Code");
  assert.equal(backFromView({ ...escape, defaultPrevented: true }, "files", false), false, "the search of the files emptied first");
  assert.equal(backFromView(escape, "terminal", true), false, "vim keeps it");
  assert.equal(backFromView({ ...escape, key: "Enter" }, "files", false), false);
  for (const held of ["ctrlKey", "altKey", "metaKey", "shiftKey"]) assert.equal(backFromView({ ...escape, [held]: true }, "files", false), false, held);
});
