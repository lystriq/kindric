// What the files view of a session shows (files-view.js), without the page: the folders the
// session works in, the changed files by folder, the tree of a folder, and what "find a file" keeps.

// Past this many lines the tree says how many it leaves out: every line is a node of the page.
export const MOST_ROWS = 500;

const LETTERS = { added: "A", modified: "M", deleted: "D", renamed: "R" };

export function letterOf(file) {
  return file ? (LETTERS[file.kind.type] ?? "") : "";
}

// Whether `path` is `folder` or inside it; a Windows path takes both separators.
function inside(folder, path) {
  const same = (text) => text.replaceAll("\\", "/").replace(/\/+$/, "");
  return same(path) === same(folder) || same(path).startsWith(`${same(folder)}/`);
}

// The folders the session works in: each working copy it changed (`session_changes`), as
// `{ directory, base, files }`, and the one it started in when no copy holds it. `chosen` is the
// index of the one to show first: the last copy with a changed file, where it works now.
export function workFolders(blocks, started) {
  const folders = blocks.filter((block) => block.type !== "removed").map((block) => ({ directory: block.copy, base: block.base ?? null, files: block.files ?? [] }));
  if (started && !folders.some((folder) => inside(folder.directory, started))) folders.unshift({ directory: started, base: null, files: [] });
  const changed = folders.findLastIndex((folder) => folder.files.length > 0);
  const home = folders.findIndex((folder) => started && inside(folder.directory, started));
  return { folders, chosen: changed !== -1 ? changed : Math.max(home, 0) };
}

const byName = (one, other) => one.name.localeCompare(other.name);

// The tree of `names`, paths with `/` between their parts: each folder has its `folders` and
// its `files`, by name.
export function treeOf(names) {
  const root = { path: "", folders: new Map(), files: [] };
  for (const name of names) {
    const parts = name.split("/");
    const file = parts.pop();
    let folder = root;
    for (const part of parts) {
      let next = folder.folders.get(part);
      if (!next) {
        next = { name: part, path: folder.path ? `${folder.path}/${part}` : part, folders: new Map(), files: [] };
        folder.folders.set(part, next);
      }
      folder = next;
    }
    folder.files.push({ name: file, path: name });
  }
  const sorted = (folder) => {
    folder.folders = [...folder.folders.values()].sort(byName);
    folder.files.sort(byName);
    folder.folders.forEach(sorted);
    return folder;
  };
  return sorted(root);
}

// The folders that lead to `path`, the outermost first.
export function foldersTo(path) {
  const parts = path.split("/").slice(0, -1);
  return parts.map((_, index) => parts.slice(0, index + 1).join("/"));
}

// The lines of the tree with the folders of `open`, at most `most`, and how many are left out.
export function treeRows(tree, open, most = MOST_ROWS) {
  const rows = [];
  let more = 0;
  const add = (row) => (rows.length < most ? rows.push(row) : (more += 1));
  const walk = (folder, depth) => {
    for (const inner of folder.folders) {
      const opened = open.has(inner.path);
      add({ type: "folder", name: inner.name, path: inner.path, depth, open: opened });
      if (opened) walk(inner, depth + 1);
    }
    for (const file of folder.files) add({ type: "file", name: file.name, path: file.path, depth });
  };
  walk(tree, 0);
  return { rows, more };
}

// The files whose path has every word of `query`, those whose name has the first word first, as
// lines of one level with their whole path.
export function foundRows(names, query, most = MOST_ROWS) {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const named = [];
  const others = [];
  for (const path of names) {
    const lower = path.toLowerCase();
    if (!words.every((word) => lower.includes(word))) continue;
    (lower.slice(lower.lastIndexOf("/") + 1).includes(words[0] ?? "") ? named : others).push(path);
  }
  const found = [...named, ...others];
  return { rows: found.slice(0, most).map((path) => ({ type: "file", name: path, path, depth: 0 })), more: Math.max(found.length - most, 0) };
}

// The changed files, under the folder each is in: `{ type: "group", name }` before the files of
// each folder, by path, those at the top first, without a head. A file is
// `{ type: "file", name, path, depth: 0 }`.
export function changedRows(files) {
  const groups = new Map();
  for (const file of files) {
    const cut = file.path.lastIndexOf("/");
    const folder = cut === -1 ? "" : file.path.slice(0, cut + 1);
    if (!groups.has(folder)) groups.set(folder, []);
    groups.get(folder).push({ type: "file", name: file.path.slice(cut + 1), path: file.path, depth: 0 });
  }
  const rows = [];
  for (const folder of [...groups.keys()].sort((one, other) => one.localeCompare(other))) {
    if (folder) rows.push({ type: "group", name: folder });
    rows.push(...groups.get(folder).sort(byName));
  }
  return rows;
}

// How much the changed `files` change: how many, lines added and removed (a binary file counts
// none), and how many of `squares` the added lines fill.
export function changeTotals(files, squares = 5) {
  const added = files.reduce((sum, file) => sum + (file.added ?? 0), 0);
  const removed = files.reduce((sum, file) => sum + (file.removed ?? 0), 0);
  const green = added + removed === 0 ? 0 : Math.round((squares * added) / (added + removed));
  return { files: files.length, added, removed, green };
}

// The whole path of the file `name` of `directory`, with the separators of that folder.
export function wholePath(directory, name) {
  const windows = /^([A-Za-z]:|\\\\)/.test(directory);
  const separator = windows ? "\\" : "/";
  return `${directory.replace(/[\\/]+$/, "")}${separator}${windows ? name.replaceAll("/", "\\") : name}`;
}
