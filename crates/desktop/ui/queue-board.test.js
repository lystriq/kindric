// Tests of the queue of the control center: `node --test crates/desktop/ui/queue-board.test.js`.
// Requests have the shape of overview.rs's Request.

import { test } from "node:test";
import assert from "node:assert/strict";
import { askedLine, canSetAside, choiceOfKey, handledOf, isShown, nextInMiddle, nextRound, offeredBy, offeredByKey, queueOf, saidOf } from "./queue-board.js";

const ask = (id, at, question = "Je fusionne ?") => ({ id, session_id: `s-${id}`, asked_at: at, kind: "ask", question, context: "c", from_reply: true });
const permission = (id, at) => ({ id, session_id: `s-${id}`, asked_at: at, kind: "permission", tool: "Bash", input: { command: "cargo build", description: "Build" } });
const choices = (id, at, questions) => ({ id, session_id: `s-${id}`, asked_at: at, kind: "question", questions });
const ids = (requests) => requests.map((request) => request.id);

test("the oldest request comes first, those put off last in the order they were put off", () => {
  const requests = [ask("c", 30), ask("a", 10), permission("b", 20), ask("d", 10)];
  assert.deepEqual(ids(queueOf(requests)), ["a", "d", "b", "c"]);
  assert.deepEqual(ids(queueOf(requests, ["a"])), ["d", "b", "c", "a"]);
  assert.deepEqual(ids(queueOf(requests, ["b", "a"])), ["d", "c", "b", "a"]);
  assert.deepEqual(ids(queueOf(requests, ["gone"])), ["a", "d", "b", "c"], "an id no longer there changes nothing");
});

test("a round gathers what came since nothing waited, and ends with an empty queue", () => {
  let round = nextRound([], [ask("a", 1), ask("b", 2)]);
  assert.deepEqual(ids(round), ["a", "b"]);
  round = nextRound(round, [ask("b", 2), ask("c", 3)]);
  assert.deepEqual(ids(round), ["a", "b", "c"], "a handled, c new");
  assert.deepEqual(ids(handledOf(round, [ask("b", 2), ask("c", 3)])), ["a"]);
  assert.deepEqual(nextRound(round, []), [], "nothing waits: the next request starts a round");
});

test("an answer says in a few words what it said", () => {
  assert.equal(saidOf({ kind: "allow" }), "allowed");
  assert.equal(saidOf({ kind: "deny" }), "denied");
  assert.equal(saidOf({ kind: "text", text: "oui" }), "oui");
  assert.equal(saidOf({ kind: "choices", answers: { "Quel taux ?": "0,8 %", "Où ?": ["a", "b"] } }), "0,8 % · a, b");
});

test("a request says what it asks in one line", () => {
  assert.equal(askedLine(ask("a", 1, "Je fusionne ?")), "Je fusionne ?");
  assert.equal(askedLine(permission("b", 1)), "wants to run cargo build");
  assert.equal(askedLine(choices("c", 1, [{ question: "Quel taux ?", options: [] }])), "Quel taux ?");
  assert.equal(askedLine(choices("d", 1, [])), "asks a question");
});

test("only a request no hook waits for can be set aside", () => {
  assert.equal(canSetAside(ask("a", 1)), true);
  assert.equal(canSetAside(permission("b", 1)), false);
  assert.equal(canSetAside(choices("c", 1, [])), false);
});

test("a digit picks an option of a question asked alone, the one after the last opens other", () => {
  const one = choices("a", 1, [{ question: "Quel taux ?", options: [{ label: "0,5 %" }, { label: "0,8 %" }] }]);
  assert.deepEqual(choiceOfKey(one, "2"), { question: "Quel taux ?", label: "0,8 %", multiSelect: false });
  assert.deepEqual(choiceOfKey(one, "3"), { question: "Quel taux ?", other: true });
  assert.equal(choiceOfKey(one, "4"), null, "nothing after other");
  assert.equal(choiceOfKey(one, "0"), null);
  assert.equal(choiceOfKey(one, "x"), null);
  const many = choices("m", 1, [{ question: "Où ?", multiSelect: true, options: [{ label: "a" }] }]);
  assert.deepEqual(choiceOfKey(many, "1"), { question: "Où ?", label: "a", multiSelect: true });
  const two = choices("b", 1, [{ question: "A ?", options: [{ label: "1" }] }, { question: "B ?", options: [{ label: "2" }] }]);
  assert.equal(choiceOfKey(two, "1"), null, "several questions: picked with the mouse");
  assert.equal(choiceOfKey(permission("c", 1), "1"), null);
});

test("one click answers the choices of a kindric ask and a question with a single answer", () => {
  const offered = [{ label: "Left", why: "Room.", image: "a.1.png" }, { label: "Top" }];
  assert.deepEqual(offeredBy({ ...ask("a", 1), choices: offered }), offered);
  assert.equal(offeredBy(ask("a", 1)), null, "a question without choices keeps its field alone");
  const color = { question: "Red or blue?", options: [{ label: "Red", description: "Warm" }, { label: "Blue" }] };
  assert.deepEqual(offeredBy(choices("b", 1, [color])), [{ label: "Red", why: "Warm" }, { label: "Blue", why: undefined }]);
  assert.equal(offeredBy(choices("c", 1, [{ ...color, multiSelect: true }])), null, "several answers are sent together");
  assert.equal(offeredBy(choices("d", 1, [color, color])), null);
  assert.equal(offeredBy(choices("e", 1, [])), null);
  assert.equal(offeredBy(permission("f", 1)), null);
});

test("a digit marks an answer offered, the one after the last goes to the field", () => {
  const request = { ...ask("a", 1), choices: [{ label: "Left" }, { label: "Top" }] };
  assert.deepEqual(offeredByKey(request, "2"), { label: "Top" });
  assert.deepEqual(offeredByKey(request, "3"), { other: true });
  for (const key of ["0", "4", "x", "Enter"]) assert.equal(offeredByKey(request, key), null, key);
  assert.equal(offeredByKey(ask("b", 1), "1"), null);
});

test("what a session shows waits behind the questions, and leaves them the middle", () => {
  const shown = (id, at) => ({ id, session_id: `s-${id}`, asked_at: at, kind: "show", text: "The new menu", images: [`${id}.0.png`] });
  const [question, first, second] = [ask("q", 9), shown("a", 1), shown("b", 2)];
  assert.deepEqual([isShown(first), isShown(question), canSetAside(first)], [true, false, false]);
  assert.equal(askedLine(first), "shows The new menu");
  assert.equal(offeredBy(first), null);
  assert.equal(nextInMiddle([]), null);
  assert.equal(nextInMiddle([question, first]), question);
  assert.equal(nextInMiddle([first, second], { current: "b" }), second, "the one there stays among those shown");
  assert.equal(nextInMiddle([question, first], { current: "a" }), question, "a question takes its place");
  assert.equal(nextInMiddle([question, first], { current: "a", writing: true }), first, "not while the user writes");
  assert.equal(nextInMiddle([question, first], { current: "q", picked: "s-a" }), first, "the row picked decides");
  assert.equal(nextInMiddle([question, first], { picked: "s-none" }), question);
  const other = ask("r", 1);
  assert.equal(nextInMiddle([other, question], { current: "q" }), question, "a question there stays");
});
