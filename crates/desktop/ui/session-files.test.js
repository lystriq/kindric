import assert from "node:assert/strict";
import { test } from "node:test";

import { changedRows, changeTotals, foldersTo, foundRows, letterOf, treeOf, treeRows, wholePath, workFolders } from "./session-files.js";

const file = (path, type = "modified") => ({ path, kind: { type }, added: 1, removed: 0 });
const changes = (copy, ...files) => ({ type: "changes", copy, base: "abc", files });

test("the last copy with a changed file is the one shown", () => {
  const { folders, chosen } = workFolders([changes("/p", file("a")), changes("/p/.worktrees/x", file("b")), changes("/q")], "/p");
  assert.deepEqual(folders.map((folder) => folder.directory), ["/p", "/p/.worktrees/x", "/q"]);
  assert.equal(chosen, 1);
});

test("a session that changed nothing shows the folder it started in", () => {
  assert.deepEqual(workFolders([], "/p"), { folders: [{ directory: "/p", base: null, files: [] }], chosen: 0 });
  assert.equal(workFolders([changes("/q"), changes("/p")], "/p/src").chosen, 1);
  assert.deepEqual(workFolders([], null).folders, []);
});

test("the folder it started in comes with the copies it changed elsewhere, a removed copy does not", () => {
  const { folders, chosen } = workFolders([{ type: "removed", copy: "/gone" }, changes("/q", file("a"))], "/p");
  assert.deepEqual(folders.map((folder) => folder.directory), ["/p", "/q"]);
  assert.equal(chosen, 1);
  assert.equal(workFolders([{ type: "failed", copy: "/p", error: "no git" }], "/p").folders.length, 1);
});

test("a folder with the same beginning does not hold another, and Windows paths compare", () => {
  assert.equal(workFolders([changes("/p/app")], "/p/app-2").folders.length, 2);
  assert.equal(workFolders([changes("C:/p")], "C:\\p\\src").folders.length, 1);
});

const NAMES = ["README.md", "src/cart.ts", "src/lib/money.ts", "test/cart.test.ts", "src/app.ts"];

test("the tree has the folders first, each by name, and only open ones show their files", () => {
  const tree = treeOf(NAMES);
  const shown = (open) => treeRows(tree, new Set(open)).rows.map((row) => `${"  ".repeat(row.depth)}${row.name}`);
  assert.deepEqual(shown([]), ["src", "test", "README.md"]);
  assert.deepEqual(shown(["src"]), ["src", "  lib", "  app.ts", "  cart.ts", "test", "README.md"]);
  assert.deepEqual(shown(["src/lib"]), ["src", "test", "README.md"]);
});

test("the lines left out are counted", () => {
  const { rows, more } = treeRows(treeOf(NAMES), new Set(["src"]), 4);
  assert.equal(rows.length, 4);
  assert.equal(more, 2);
  assert.equal(foundRows(NAMES, "ts", 2).more, 2);
});

test("the folders that lead to a file", () => {
  assert.deepEqual(foldersTo("src/lib/money.ts"), ["src", "src/lib"]);
  assert.deepEqual(foldersTo("README.md"), []);
});

test("a search takes every word anywhere in the path, names first", () => {
  const found = (query) => foundRows(["cart/index.ts", ...NAMES], query).rows.map((row) => row.path);
  assert.deepEqual(found("cart"), ["src/cart.ts", "test/cart.test.ts", "cart/index.ts"]);
  assert.deepEqual(found("MONEY src"), ["src/lib/money.ts"]);
  assert.deepEqual(found("nothing"), []);
});

test("the changed files under their folder, those at the top first", () => {
  const files = [file("src/tax.rs"), file("README.md", "added"), file("tests/cart.rs"), file("src/cart.rs"), file("src/lib/a.rs")];
  const shown = changedRows(files).map((row) => (row.type === "group" ? `[${row.name}]` : `${row.name} ${row.path}`));
  assert.deepEqual(shown, ["README.md README.md", "[src/]", "cart.rs src/cart.rs", "tax.rs src/tax.rs", "[src/lib/]", "a.rs src/lib/a.rs", "[tests/]", "cart.rs tests/cart.rs"]);
  assert.deepEqual(changedRows([]), []);
});

test("how much the files change, a binary one counting no line", () => {
  const files = [{ ...file("a"), added: 8, removed: 7 }, { ...file("b"), added: 26, removed: 0 }, { ...file("c"), added: null, removed: null }];
  assert.deepEqual(changeTotals(files), { files: 3, added: 34, removed: 7, green: 4 });
  assert.deepEqual(changeTotals([]), { files: 0, added: 0, removed: 0, green: 0 });
});

test("a whole path takes the separators of its folder", () => {
  assert.equal(wholePath("/p/", "src/a.ts"), "/p/src/a.ts");
  assert.equal(wholePath("C:\\p", "src/a.ts"), "C:\\p\\src\\a.ts");
});

test("the letter of a change", () => {
  assert.equal(letterOf(file("a", "added")), "A");
  assert.equal(letterOf(undefined), "");
});
