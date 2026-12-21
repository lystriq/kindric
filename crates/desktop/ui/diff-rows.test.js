// Tests of the rows of a diff: `node --test crates/desktop/ui/diff-rows.test.js`.

import assert from "node:assert/strict";
import { test } from "node:test";

import { changeBlocks, changedWords, diffRows, gutterOf, gutterWidth, shownRows, stripMarks } from "./diff-rows.js";

// A whole-file diff as git gives it with `--unified` larger than the file.
const WHOLE = [
  "diff --git a/cart.rs b/cart.rs",
  "index 1111111..2222222 100644",
  "--- a/cart.rs",
  "+++ b/cart.rs",
  "@@ -1,12 +1,13 @@",
  " one",
  " two",
  " three",
  " four",
  " five",
  "-    self.lines.push(line);",
  "+    self.lines.insert(line);",
  "+    added",
  " six",
  " seven",
  " eight",
  " nine",
  " ten",
  "-gone",
  "\\ No newline at end of file",
  "+back",
  "",
].join("\n");

const kinds = (rows) => rows.map((row) => (row.kind === "fold" ? `fold ${row.start}+${row.count}` : `${row.kind} ${row.old ?? "."} ${row.now ?? "."}`));

test("each line of the diff with its numbers before and after, the header left out", () => {
  const { rows, notes } = diffRows(WHOLE);
  assert.deepEqual(notes, []);
  assert.deepEqual(kinds(rows), [
    "same 1 1", "same 2 2", "same 3 3", "same 4 4", "same 5 5", "del 6 .", "add . 6", "add . 7",
    "same 7 8", "same 8 9", "same 9 10", "same 10 11", "same 11 12", "del 12 .", "add . 13",
  ]);
  assert.equal(rows[5].text, "    self.lines.push(line);");
  assert.equal(rows[0].text, "one");
  assert.deepEqual(rows.map((row) => row.index), rows.map((_, index) => index));
});

test("a part that starts further down counts from its own numbers", () => {
  const { rows } = diffRows("@@ -10,2 +12,2 @@\n a\n-b\n+c\n");
  assert.deepEqual(kinds(rows), ["same 10 12", "del 11 .", "add . 13"]);
});

test("a new file, a binary one and one cut at its end say so instead of showing", () => {
  assert.deepEqual(kinds(diffRows("new file\n+hi\n+there\n").rows), ["add . 1", "add . 2"]);
  assert.deepEqual(diffRows("new binary file").notes, ["new binary file"]);
  assert.deepEqual(diffRows("new file, too big to show (2048 KB)").notes, ["new file, too big to show (2048 KB)"]);
  const binary = diffRows("diff --git a/x.png b/x.png\nindex 1..2 100644\nBinary files a/x.png and b/x.png differ\n");
  assert.deepEqual(binary, { rows: [], notes: ["Binary files a/x.png and b/x.png differ"] });
  const cut = diffRows("@@ -1,2 +1,2 @@\n a\n-b\n… 40 more lines not shown\n");
  assert.deepEqual(cut.notes, ["… 40 more lines not shown"]);
  assert.equal(cut.rows.length, 2);
  assert.deepEqual(diffRows(""), { rows: [], notes: [] });
  assert.deepEqual(diffRows("diff --git a/a b/b\nsimilarity index 100%\nrename from a\nrename to b\n"), { rows: [], notes: [] });
});

test("a removed line and the one that replaces it mark the words that changed", () => {
  const { rows } = diffRows("@@ -1,2 +1,2 @@\n a\n-    self.lines.push(line);\n+    self.lines.insert(line);\n");
  assert.deepEqual(rows[1].parts, [
    { text: "    self.lines.", changed: false },
    { text: "push", changed: true },
    { text: "(line);", changed: false },
  ]);
  assert.deepEqual(rows[2].parts.map((part) => part.text), ["    self.lines.", "insert", "(line);"]);
  // One removed for two added: no pairs, no words marked.
  const whole = diffRows(WHOLE).rows;
  assert.equal(whole[5].parts, undefined);
  assert.equal(whole[6].parts, undefined);
  assert.equal(whole[13].parts, undefined, "nothing kept, nothing to mark");
});

test("the words: nothing marked when the whole line changed, letters of any language kept together", () => {
  assert.equal(changedWords("abc", "xyz"), null);
  assert.deepEqual(changedWords("prix = 10", "prix = 12"), [
    [{ text: "prix = ", changed: false }, { text: "10", changed: true }],
    [{ text: "prix = ", changed: false }, { text: "12", changed: true }],
  ]);
  assert.deepEqual(changedWords("é là", "é ici").map((parts) => parts.at(-1).text), ["là", "ici"]);
  assert.deepEqual(changedWords("a b", "a b c")[0], [{ text: "a b", changed: false }]);
});

test("the changes are the runs of added and removed lines", () => {
  assert.deepEqual(changeBlocks(diffRows(WHOLE).rows), [{ start: 5, end: 8 }, { start: 13, end: 15 }]);
  assert.deepEqual(changeBlocks([]), []);
});

test("changes only: three unchanged lines around each change, the rest folded until opened", () => {
  const { rows } = diffRows(WHOLE);
  assert.equal(shownRows(rows, true), rows);
  const folded = shownRows(rows, false, new Set(), 1);
  assert.deepEqual(kinds(folded), [
    "fold 0+4", "same 5 5", "del 6 .", "add . 6", "add . 7", "same 7 8", "fold 9+3", "same 11 12", "del 12 .", "add . 13",
  ]);
  assert.equal(kinds(shownRows(rows, false, new Set([9]), 1)).length, 12);
  // Fewer than three lines to fold stay as they are.
  assert.deepEqual(kinds(shownRows(rows, false)).filter((kind) => kind.startsWith("fold")), []);
  assert.deepEqual(shownRows([], false), []);
});

test("the gutter: both numbers right aligned, then the sign", () => {
  const { rows } = diffRows(WHOLE);
  assert.equal(gutterWidth(rows), 2);
  assert.equal(gutterOf(rows[0], 2), " 1  1  ");
  assert.equal(gutterOf(rows[5], 2), " 6    -");
  assert.equal(gutterOf(rows[6], 3), "      6 +");
  assert.equal(gutterWidth([{ old: 1200, now: 980 }]), 4);
});

test("the strip beside the text: a mark per run of added or removed lines, where it is", () => {
  const { rows } = diffRows(WHOLE);
  const marks = stripMarks(rows, changeBlocks(rows));
  assert.deepEqual(marks.map((mark) => [mark.kind, mark.block]), [["del", 0], ["add", 0], ["del", 1], ["add", 1]]);
  assert.equal(marks[0].top, 5 / 15);
  assert.equal(marks[1].height, 2 / 15);
  assert.deepEqual(stripMarks([], []), []);
});
