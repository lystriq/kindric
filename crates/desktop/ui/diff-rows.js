// The diff of one file as the files view shows it (files-view.js), without the page: its lines
// with their numbers before and after, the words a changed line changes, the changes to jump to,
// and the long unchanged parts folded.

// Unchanged lines kept on each side of a change when the rest is folded.
export const AROUND = 3;
// Fewer unchanged lines than this stay shown: their fold would take as much room.
const LEAST_FOLDED = 3;
// A changed line longer than this keeps its colour without its words marked.
const LONGEST_MARKED = 1000;

// Lines of git's header, before the first part of the diff.
const HEADER = /^(diff --git |index |--- |\+\+\+ |new file mode|deleted file mode|old mode|new mode|similarity index|dissimilarity index|rename from|rename to|copy from|copy to)/;

// The rows of `diff`, one file's diff as `file_diff` gives it: `{ kind, old, now, text, index }`
// with `kind` "same", "add" or "del", and `old`, `now` its numbers before and after (null on the
// side it is not on). `notes` are the lines that say something instead of showing it: a binary
// file, one too big, the lines cut at the end.
export function diffRows(diff) {
  const rows = [];
  const notes = [];
  // An untracked file comes without a part: its lines count from 1.
  let old = 1;
  let now = 1;
  let inPart = false;
  const add = (kind, text) => {
    rows.push({ kind, old: kind === "add" ? null : old++, now: kind === "del" ? null : now++, text, index: rows.length });
  };
  for (const line of diff.replace(/\r?\n$/, "").split(/\r?\n/)) {
    const part = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(line);
    if (part) {
      inPart = true;
      old = Number(part[1]) || 1;
      now = Number(part[2]) || 1;
    } else if (line.startsWith("\\")) continue;
    else if (line.startsWith("… ")) notes.push(line);
    else if (inPart && line.startsWith("+")) add("add", line.slice(1));
    else if (inPart && line.startsWith("-")) add("del", line.slice(1));
    else if (inPart) add("same", line.slice(1));
    else if (line.startsWith("+") && !line.startsWith("+++ ")) add("add", line.slice(1));
    else if (line !== "" && line !== "new file" && !HEADER.test(line)) notes.push(line);
  }
  markWords(rows);
  return { rows, notes };
}

// The parts of a line: letters and digits together, spaces together, each other sign alone.
function tokens(text) {
  return text.match(/[\p{L}\p{N}_]+|\s+|[^\p{L}\p{N}_\s]/gu) ?? [];
}

// What `before` and `after` keep at their start and end, and what changes between: each as
// `[{ text, changed }]`, or null when nothing is kept and the whole line changes.
export function changedWords(before, after) {
  const one = tokens(before);
  const other = tokens(after);
  let start = 0;
  while (start < one.length && start < other.length && one[start] === other[start]) start += 1;
  let end = 0;
  while (end < one.length - start && end < other.length - start && one[one.length - 1 - end] === other[other.length - 1 - end]) end += 1;
  if (start === 0 && end === 0) return null;
  const parts = (list) =>
    [
      { text: list.slice(0, start).join(""), changed: false },
      { text: list.slice(start, list.length - end).join(""), changed: true },
      { text: list.slice(list.length - end).join(""), changed: false },
    ].filter((piece) => piece.text !== "");
  return [parts(one), parts(other)];
}

// Removed lines followed by as many added ones are read in pairs, the first with the first: each
// line of a pair gets its `parts`, with the words that changed marked.
function markWords(rows) {
  for (const { start, end } of changeBlocks(rows)) {
    const removed = rows.slice(start, end).filter((row) => row.kind === "del");
    const added = rows.slice(start, end).filter((row) => row.kind === "add");
    if (removed.length !== added.length) continue;
    removed.forEach((row, at) => {
      const pair = added[at];
      if (row.text.length > LONGEST_MARKED || pair.text.length > LONGEST_MARKED) return;
      const parts = changedWords(row.text, pair.text);
      if (parts) [row.parts, pair.parts] = parts;
    });
  }
}

// The changes of `rows`: each run of added and removed lines, as `{ start, end }` indexes.
export function changeBlocks(rows) {
  const blocks = [];
  rows.forEach((row, index) => {
    if (row.kind === "same") return;
    const last = blocks.at(-1);
    if (last && last.end === index) last.end = index + 1;
    else blocks.push({ start: index, end: index + 1 });
  });
  return blocks;
}

// What is drawn of `rows`: every row when `whole`; otherwise the changes with `around` unchanged
// lines on each side, the rest folded as `{ kind: "fold", start, count }`, except the folds whose
// `start` is in `opened`.
export function shownRows(rows, whole, opened = new Set(), around = AROUND) {
  if (whole) return rows;
  const shown = [];
  let at = 0;
  while (at < rows.length) {
    if (rows[at].kind !== "same") {
      shown.push(rows[at]);
      at += 1;
      continue;
    }
    let end = at;
    while (end < rows.length && rows[end].kind === "same") end += 1;
    const from = at === 0 ? 0 : at + around;
    const to = end === rows.length ? end : end - around;
    if (to - from >= LEAST_FOLDED && !opened.has(from)) {
      shown.push(...rows.slice(at, from), { kind: "fold", start: from, count: to - from }, ...rows.slice(to, end));
    } else shown.push(...rows.slice(at, end));
    at = end;
  }
  return shown;
}

// The numbers and the sign before a row, `width` digits each: "  9  10 + ".
export function gutterOf(row, width) {
  const number = (value) => (value === null ? "" : String(value)).padStart(width);
  const sign = { add: "+", del: "-" }[row.kind] ?? " ";
  return `${number(row.old)} ${number(row.now)} ${sign}`;
}

// The digits of the largest number of `rows`.
export function gutterWidth(rows) {
  const last = rows.reduce((most, row) => Math.max(most, row.old ?? 0, row.now ?? 0), 0);
  return Math.max(String(last).length, 2);
}

// The marks of the strip beside the text: each run of added or removed lines as
// `{ kind, top, height, block }`, in parts of the rows `shown` (0 to 1), `block` the index of its
// change in `changeBlocks`.
export function stripMarks(shown, blocks) {
  const marks = [];
  const blockOf = new Map();
  blocks.forEach((block, number) => {
    for (let index = block.start; index < block.end; index += 1) blockOf.set(index, number);
  });
  shown.forEach((row, place) => {
    if (row.kind !== "add" && row.kind !== "del") return;
    const last = marks.at(-1);
    if (last && last.kind === row.kind && last.end === place) last.end = place + 1;
    else marks.push({ kind: row.kind, start: place, end: place + 1, block: blockOf.get(row.index) });
  });
  const total = Math.max(shown.length, 1);
  return marks.map(({ kind, start, end, block }) => ({ kind, top: start / total, height: (end - start) / total, block }));
}
