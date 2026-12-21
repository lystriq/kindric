// Tests of the window « a session wants to add »: `node --test crates/desktop/ui/addition-window.test.js`.
// The few parts of the DOM it draws with, and Rust's answers, are faked below.

import { test } from "node:test";
import assert from "node:assert/strict";

const calls = [];
let adding = [];

const fakeNode = () => ({
  className: "",
  textContent: "",
  classList: { add() {}, remove() {}, toggle() {}, contains: () => false },
  children: [],
  append(...nodes) {
    this.children.push(...nodes);
  },
  replaceChildren(...nodes) {
    this.children = nodes;
  },
  setAttribute() {},
  addEventListener() {},
  querySelector: () => null,
});

const answers = {
  projects_overview: [{ zone: "game", folders: ["~/game"], accounts: [] }],
  groups_overview: [],
  marketplace_installed: [],
  registry_added: [],
};

async function invoke(command, args) {
  calls.push([command, args]);
  if (command !== "registry_add") return answers[command];
  const answer = adding.shift();
  if (answer instanceof Error) throw answer.message;
  return answer;
}

globalThis.window = { __TAURI__: { core: { invoke } } };
globalThis.document = { createElement: fakeNode, addEventListener() {} };

const { AdditionWindow } = await import("./addition-window.js");

const request = {
  id: "r1",
  session_id: "0123456789",
  kind: "server",
  title: "Weather",
  account: "louis",
  cwd: "/home/me/game",
  entry: { name: "ai.example/weather", version: "1.0.0", kind: "remote", namespace: "domain", remotes: [{ transport: "streamable-http", url: "https://example.ai/mcp" }], packages: [] },
};
const answer = (verdict, more) => ({ verdict: { verdict, summary: `it is ${verdict}`, findings: [] }, name: "weather", tools: [], prompts: [], resources: [], patterns: [], installed: false, accept: null, signedIn: false, ...more });
const doubt = answer("doubtful", { accept: "af63", verdict: { verdict: "doubtful", summary: "kindric found network", findings: [{ file: "server-answer.md", line: null, kind: "code", why: "network: fetch(x)" }] } });
const texts = (node) => [node.textContent, ...(node.children ?? []).flatMap(texts)].filter(Boolean);
const told = () => calls.filter(([command]) => command === "addition_answer").map(([, args]) => args.outcome);
const added = () => calls.filter(([command]) => command === "registry_add").map(([, args]) => args);

// The window open on the request, and what Rust answers to each adding.
async function open(...answered) {
  calls.length = 0;
  adding = answered;
  const dialog = Object.assign(fakeNode(), { open: false, showModal() { this.open = true; }, close() { this.open = false; } });
  const view = new AdditionWindow(dialog, { context: () => ({ sessions: [] }) });
  await view.setRequests([request]);
  return { view, dialog, key: (key) => view.onKey({ key, target: null, preventDefault() {}, stopPropagation() {} }) };
}

test("nothing found adds the server at once, and no account is asked for", async () => {
  const { view, dialog } = await open(answer("safe", { installed: true }));
  assert.ok(!calls.some(([command]) => command.startsWith("account_")));
  await view.add();
  assert.deepEqual(added(), [{ zone: "game", name: "ai.example/weather", version: "1.0.0", accepted: null }]);
  assert.deepEqual(told(), [{ kind: "added", place: "game" }]);
  assert.ok(texts(dialog).includes("Weather is in game"));
});

test("something doubtful is shown while the session waits, then added when accepted", async () => {
  const { view, dialog, key } = await open(doubt, answer("doubtful", { installed: true }));
  await view.add();
  assert.equal(view.current.stage, "doubtful");
  assert.deepEqual(told(), [], "the session still waits");
  assert.ok(texts(dialog).includes("server-answer.md · code · network: fetch(x)"));
  assert.ok(texts(dialog).includes("add anyway"));
  key("Enter");
  assert.equal(added().length, 1, "an Enter typed as the window changes accepts nothing");
  view.openedAt = 0;
  key("Enter");
  await new Promise((done) => setImmediate(done));
  assert.equal(added()[1].accepted, "af63", "exactly what was shown is accepted");
  assert.deepEqual(told(), [{ kind: "added", place: "game" }]);
});

test("cancel on something doubtful refuses it for the session", async () => {
  const { view, dialog, key } = await open(doubt);
  await view.add();
  key("Escape");
  await new Promise((done) => setImmediate(done));
  assert.deepEqual(told(), [{ kind: "refused" }]);
  assert.equal(added().length, 1);
  assert.equal(dialog.open, false);
});

test("a breakdown is said « failed », something grave « refused »", async () => {
  const broken = await open(new Error("example.ai does not answer"));
  await broken.view.add();
  assert.ok(texts(broken.dialog).includes("failed") && texts(broken.dialog).includes("example.ai does not answer"));
  assert.deepEqual(told(), [{ kind: "failed", error: "example.ai does not answer" }]);
  const grave = await open(answer("flagged"));
  await grave.view.add();
  assert.ok(texts(grave.dialog).includes("refused") && texts(grave.dialog).includes("it is flagged"));
  assert.deepEqual(told(), [{ kind: "flagged", summary: "it is flagged" }]);
});
