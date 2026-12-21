// The files of a session, in its pane in place of the session (decision 845): on the left the
// files it changed, by folder, or the whole tree of the folder it works in; on the right the file
// chosen, a changed one as a diff of the whole file (decision 857): unchanged lines grey, removed
// red, added green. Read only: "open in editor" is for the rest.

import { homeShort } from "./addition-board.js";
import { element } from "./artifact-dom.js";
import { changeBlocks, diffRows, gutterOf, gutterWidth, shownRows, stripMarks } from "./diff-rows.js";
import { icon } from "./icons.js";
import { changedRows, changeTotals, foldersTo, foundRows, letterOf, treeOf, treeRows, wholePath, workFolders } from "./session-files.js";

const { invoke } = window.__TAURI__.core;

const COPIED_SHOWN = 1200;

function link(text, title, run) {
  const node = element("button", "view-link", text);
  node.title = title;
  node.onclick = run;
  return node;
}

// Two or more choices side by side, the one in use marked.
function choices(names, run) {
  const node = element("span", "files-choices");
  node.append(...names.map((name) => link(name, "", () => run(name))));
  return node;
}

function mark(node, chosen) {
  for (const choice of node.children) choice.classList.toggle("on", choice.textContent === chosen);
}

function counts(added, removed) {
  return [element("span", "change-added", `+${added}`), " ", element("span", "change-removed", `−${removed}`)];
}

// The lines of a text without the empty one after its last line break.
function linesOf(text) {
  return text.replace(/\r?\n$/, "").split(/\r?\n/);
}

export class FilesView {
  // `session` is `{ account, short_id }`, `startedIn()` the folder it started in, or null.
  constructor(session, { startedIn, onError }) {
    this.session = session;
    this.startedIn = startedIn;
    this.onError = onError;
    // The folders of the session, the one shown, and its files (`folder_files`).
    this.folders = [];
    this.folder = null;
    this.names = [];
    this.tree = treeOf([]);
    // The changed files of the folder shown, by path.
    this.changes = new Map();
    this.open = new Set();
    // "changed" lists the changed files, "all files" the tree of the folder.
    this.listing = "changed";
    // The line of the list the keys are on, and the file shown on the right.
    this.cursor = null;
    this.shown = null;
    // The diff of the file shown, null for a file that did not change: `{ rows, notes, blocks }`;
    // the change the keys went to, the whole file or the changes only, and the folds opened.
    this.diff = null;
    this.at = -1;
    this.whole = true;
    this.opened = new Set();
    this.starts = new Map();
    // Answers can cross: only the last one asked for counts.
    this.reading = 0;
    this.opening = 0;

    this.element = element("div", "view files-view");
    this.find = element("input", "files-find-input");
    this.find.type = "text";
    this.find.placeholder = "find a file";
    this.find.spellcheck = false;
    this.find.autocomplete = "off";
    this.find.oninput = () => this.drawTree();
    this.find.onkeydown = (event) => this.onFindKey(event);
    const find = element("label", "files-find");
    find.append(icon("search"), this.find);
    this.copies = element("select", "files-copies");
    this.copies.title = "the working copies of this session";
    this.copies.onchange = () => this.choose(this.folders[this.copies.selectedIndex]);
    this.summary = element("div", "files-summary");
    this.list = element("div", "files-tree");
    this.list.tabIndex = 0;
    this.list.setAttribute("role", "tree");
    this.list.onkeydown = (event) => this.onTreeKey(event);
    this.list.onclick = (event) => {
      const row = event.target.closest(".files-row");
      if (row) this.press(this.rows[Number(row.dataset.index)]);
    };
    this.listings = choices(["changed", "all files"], (name) => this.showListing(name));
    const foot = element("div", "files-foot");
    foot.append(this.listings);
    const side = element("div", "files-side");
    side.append(find, this.copies, this.summary, this.list, foot);

    this.name = element("span", "value");
    this.counts = element("span", "files-counts");
    this.place = element("span", "files-place");
    this.previous = link("‹", "the change before (p)", () => this.step(-1));
    this.next = link("›", "the next change (n)", () => this.step(1));
    this.steps = element("span", "files-steps");
    this.steps.append(this.place, this.previous, this.next);
    this.modes = choices(["whole file", "changes only"], (name) => this.showWhole(name === "whole file"));
    this.copyPath = link("copy path", "copy the whole path of this file", () => this.copy());
    this.editor = link("open in editor", "open this file in the editor of the system", () =>
      invoke("open_folder_file", { directory: this.folder.directory, name: this.shown }).catch((error) => this.onError(`${error}`)),
    );
    const bar = element("div", "view-bar");
    bar.append(this.name, this.counts, this.steps, element("span", "files-space"), this.modes, this.copyPath, this.editor);
    this.text = element("div", "files-text");
    this.text.tabIndex = 0;
    this.text.onkeydown = (event) => this.onTextKey(event);
    this.text.onclick = (event) => {
      const fold = event.target.closest(".diff-fold");
      if (fold) this.unfold(Number(fold.dataset.start));
    };
    this.strip = element("div", "files-strip");
    this.strip.onclick = (event) => {
      const at = event.target.closest(".files-mark");
      if (at) this.goTo(Number(at.dataset.block));
    };
    const body = element("div", "files-body");
    body.append(this.text, this.strip);
    const main = element("div", "files-main");
    main.append(bar, body);
    this.element.append(side, main);
    this.rows = [];
    this.say("reading the files…");
  }

  // Read again each time: the session writes meanwhile. What is chosen, open and scrolled stays.
  async show() {
    const reading = ++this.reading;
    const blocks = await invoke("session_changes", { account: this.session.account, shortId: this.session.short_id }).catch(() => []);
    if (reading !== this.reading) return;
    const { folders, chosen } = workFolders(blocks, this.startedIn());
    this.folders = folders;
    if (folders.length === 0) {
      this.say("the folder of this session is not known yet: try again in a moment");
      return;
    }
    const kept = folders.find((folder) => folder.directory === this.folder?.directory);
    await this.choose(kept ?? folders[chosen]);
  }

  async choose(folder) {
    const reading = ++this.reading;
    const other = folder.directory !== this.folder?.directory;
    this.folder = folder;
    this.copies.replaceChildren(...this.folders.map((known) => element("option", "", homeShort(known.directory))));
    this.copies.selectedIndex = this.folders.indexOf(folder);
    this.copies.hidden = this.folders.length < 2;
    let listing;
    try {
      listing = await invoke("folder_files", { directory: folder.directory });
    } catch (error) {
      if (reading !== this.reading) return;
      this.names = [];
      this.tree = treeOf([]);
      this.drawTree();
      this.say(`${error}`);
      return;
    }
    if (reading !== this.reading) return;
    this.cut = listing.cut;
    this.changes = new Map(folder.files.map((file) => [file.path, file]));
    // A deleted file is not in the folder any more: it keeps its line, for its diff.
    this.names = [...new Set([...listing.files, ...this.changes.keys()])];
    this.tree = treeOf(this.names);
    if (other) {
      this.open = new Set(folder.files.flatMap((file) => foldersTo(file.path)));
      this.shown = null;
      this.listing = folder.files.length > 0 ? "changed" : "all files";
    }
    if (this.shown === null || !this.names.includes(this.shown)) {
      this.shown = folder.files[0]?.path ?? null;
      this.cursor = this.shown;
    }
    this.drawTree();
    this.reveal();
    if (this.shown === null) this.say(this.names.length === 0 ? "no file in this folder" : "pick a file");
    else await this.read(!other);
  }

  focus() {
    this.list.focus();
  }

  // The changed files or the whole tree; the file shown stays when it is in the list.
  showListing(name) {
    this.listing = name;
    if (name === "all files" && this.shown) for (const folder of foldersTo(this.shown)) this.open.add(folder);
    const away = name === "changed" && !this.changes.has(this.shown) && this.changes.size > 0;
    if (away) {
      this.shown = this.folder.files[0].path;
      this.cursor = this.shown;
    } else this.cursor = this.shown ?? this.cursor;
    this.drawTree();
    this.reveal();
    if (away) this.read();
    this.list.focus();
  }

  // The list, or what "find a file" keeps of it.
  drawTree() {
    mark(this.listings, this.listing);
    const query = this.find.value.trim();
    const changed = this.listing === "changed";
    let rows;
    let more = 0;
    if (query) ({ rows, more } = foundRows(changed ? [...this.changes.keys()] : this.names, query));
    else if (changed) rows = changedRows(this.folder?.files ?? []);
    else ({ rows, more } = treeRows(this.tree, this.open));
    this.rows = rows.filter((row) => row.type !== "group");
    let index = 0;
    const nodes = rows.map((row) => (row.type === "group" ? element("div", "files-group", row.name) : this.rowNode(row, index++)));
    if (rows.length === 0 && query) nodes.push(element("p", "files-note", "no file has that name"));
    else if (rows.length === 0 && changed) nodes.push(element("p", "files-note", "this session changed nothing here yet"));
    if (more > 0) nodes.push(element("p", "files-note", `${more} more: find a file by its name`));
    else if (this.cut && !changed) nodes.push(element("p", "files-note", "this folder has more files than shown here"));
    const top = this.list.scrollTop;
    this.list.replaceChildren(...nodes);
    this.list.scrollTop = top;
    this.drawSummary(changed);
  }

  drawSummary(changed) {
    this.summary.hidden = !changed || this.changes.size === 0;
    if (this.summary.hidden) return;
    const totals = changeTotals(this.folder.files);
    const squares = element("span", "files-squares");
    for (let at = 0; at < 5; at += 1) squares.append(element("i", at < totals.green ? "add" : "del"));
    const figures = element("span", "files-figures");
    figures.append(...counts(totals.added, totals.removed));
    this.summary.replaceChildren(element("span", "", `${totals.files} ${totals.files === 1 ? "file" : "files"}`), squares, figures);
  }

  rowNode(row, index) {
    const node = element("div", `files-row ${row.type}`);
    node.dataset.index = index;
    node.style.setProperty("--depth", row.depth);
    node.setAttribute("role", "treeitem");
    node.title = row.path;
    const change = row.type === "file" ? this.changes.get(row.path) : undefined;
    const letter = letterOf(change);
    if (row.type === "folder") {
      node.setAttribute("aria-expanded", `${row.open}`);
      node.append(icon("chevron"));
    }
    if (this.listing === "changed" && letter) {
      node.append(element("span", `files-letter ${letter}`, letter), element("span", "files-name", row.name));
      const figures = element("span", "files-figures");
      if (change.added === null || change.removed === null) figures.append(element("span", "change-binary", "binary"));
      else figures.append(...counts(change.added, change.removed));
      node.append(figures);
    } else {
      node.append(element("span", "files-name", row.name));
      if (letter) node.append(element("span", `files-letter ${letter}`, letter));
    }
    node.classList.toggle("deleted", letter === "D");
    node.classList.toggle("cursor-on", row.path === this.cursor);
    node.classList.toggle("selected", row.type === "file" && row.path === this.shown);
    node.setAttribute("aria-selected", `${row.path === this.cursor}`);
    return node;
  }

  // The line the keys are on, in sight.
  reveal() {
    this.list.querySelector(".cursor-on")?.scrollIntoView({ block: "nearest" });
  }

  press(row) {
    this.cursor = row.path;
    if (row.type === "folder") {
      this.fold(row, !row.open);
      return;
    }
    const other = row.path !== this.shown;
    this.shown = row.path;
    this.drawTree();
    this.reveal();
    if (other) this.read();
  }

  fold(row, opened) {
    if (opened) this.open.add(row.path);
    else this.open.delete(row.path);
    this.drawTree();
    this.reveal();
  }

  moveTo(index) {
    const row = this.rows[Math.min(Math.max(index, 0), this.rows.length - 1)];
    if (!row) return;
    if (row.type === "file") this.press(row);
    else {
      this.cursor = row.path;
      this.drawTree();
      this.reveal();
    }
  }

  onTreeKey(event) {
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    const at = this.rows.findIndex((row) => row.path === this.cursor);
    const row = this.rows[at];
    if (event.key === "ArrowDown") this.moveTo(at + 1);
    else if (event.key === "ArrowUp") this.moveTo(at === -1 ? 0 : at - 1);
    else if (event.key === "Home") this.moveTo(0);
    else if (event.key === "End") this.moveTo(this.rows.length - 1);
    else if (event.key === "ArrowRight" && row?.type === "folder") row.open ? this.moveTo(at + 1) : this.fold(row, true);
    else if (event.key === "ArrowLeft" && row?.type === "folder" && row.open) this.fold(row, false);
    else if (event.key === "ArrowLeft") {
      const parent = this.rows.findIndex((other) => other.type === "folder" && other.path === foldersTo(this.cursor ?? "").at(-1));
      if (parent !== -1) this.moveTo(parent);
    } else if (event.key === "Enter" && row) row.type === "folder" ? this.press(row) : this.text.focus();
    else if (event.key === "/") this.find.focus();
    else if (!this.onStepKey(event)) return;
    event.preventDefault();
  }

  onTextKey(event) {
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    if (this.onStepKey(event)) event.preventDefault();
  }

  // n and p go from change to change; whether the key was one of them.
  onStepKey(event) {
    if (event.key !== "n" && event.key !== "p") return false;
    this.step(event.key === "n" ? 1 : -1);
    return true;
  }

  onFindKey(event) {
    if (event.key === "Escape" && this.find.value !== "") {
      this.find.value = "";
      this.drawTree();
      this.reveal();
    }
    // Empty, Escape goes on to the pane, which brings the session back.
    else if (event.key === "ArrowDown" || event.key === "Enter") {
      this.list.focus();
      this.moveTo(0);
    } else return;
    event.preventDefault();
  }

  // A sentence in place of a file.
  say(text) {
    this.opening += 1;
    this.diff = null;
    for (const node of [this.counts, this.steps, this.modes, this.copyPath, this.editor]) node.hidden = true;
    this.name.textContent = "";
    this.text.replaceChildren(element("p", "files-note", text));
    this.drawStrip();
  }

  // The file shown, a changed one as its diff; with `stay`, read again where it was scrolled.
  async read(stay = false) {
    const opening = ++this.opening;
    const name = this.shown;
    const { directory, base } = this.folder;
    const file = this.changes.get(name);
    let text;
    try {
      text = file
        ? await invoke("file_diff", { copy: directory, base, path: name, from: file.kind.from ?? null, whole: true })
        : await invoke("folder_file", { directory, name });
    } catch (error) {
      if (opening !== this.opening) return;
      this.drawBar(name, file);
      this.diff = null;
      this.text.replaceChildren(element("p", "files-note", `${error}`));
      this.drawSteps();
      this.drawStrip();
      return;
    }
    if (opening !== this.opening) return;
    this.drawBar(name, file);
    const top = stay ? this.text.scrollTop : 0;
    if (file) {
      const { rows, notes } = diffRows(text);
      this.diff = { rows, notes, blocks: changeBlocks(rows), kind: file.kind.type };
      if (!stay) {
        this.opened = new Set();
        this.at = -1;
      }
      this.at = Math.min(this.at, this.diff.blocks.length - 1);
      this.drawDiff();
    } else {
      this.diff = null;
      this.text.replaceChildren(this.textPage(text));
      this.drawSteps();
      this.drawStrip();
    }
    this.text.scrollTop = top;
    // A file opened starts at its first change.
    if (file && !stay && this.diff.blocks.length > 0) this.goTo(0);
  }

  drawBar(name, file) {
    this.name.textContent = file?.kind.type === "renamed" ? `${file.kind.from} → ${name}` : name;
    this.name.title = wholePath(this.folder.directory, name);
    this.counts.hidden = file === undefined;
    if (file) {
      const binary = file.added === null || file.removed === null;
      this.counts.replaceChildren(...(binary ? [element("span", "change-binary", "binary")] : counts(file.added, file.removed)));
    }
    this.copyPath.hidden = false;
    this.editor.hidden = file?.kind.type === "deleted";
  }

  // "change 2 / 3", the keys to the others, and whether the whole file shows.
  drawSteps() {
    const total = this.diff?.blocks.length ?? 0;
    this.steps.hidden = total === 0;
    this.modes.hidden = this.diff === null || this.diff.rows.length === 0;
    mark(this.modes, this.whole ? "whole file" : "changes only");
    if (total === 0) return;
    this.place.textContent = this.at === -1 ? `${total} ${total === 1 ? "change" : "changes"}` : `change ${this.at + 1} / ${total}`;
    this.previous.disabled = this.at <= 0;
    this.next.disabled = this.at >= total - 1;
  }

  // The rows of the diff, the folds of "changes only", and the strip of its changes.
  drawDiff() {
    const { rows, notes, blocks, kind } = this.diff;
    this.starts = new Map();
    if (rows.length === 0) {
      const empty = kind === "renamed" ? "only its name changed" : "nothing changed in this file any more";
      this.text.replaceChildren(...(notes.length > 0 ? notes : [empty]).map((note) => element("p", "files-note", note)));
    } else {
      const shown = shownRows(rows, this.whole, this.opened);
      const width = gutterWidth(rows);
      const startOf = new Map(blocks.map((block, number) => [block.start, number]));
      const page = element("div", "files-lines files-diff");
      // A node per line, one by one: a spread of tens of thousands passes the engine's limit on arguments.
      for (const row of shown) {
        if (row.kind === "fold") {
          const fold = element("div", "diff-fold", `⋯ ${row.count} unchanged ${row.count === 1 ? "line" : "lines"}`);
          fold.dataset.start = row.start;
          fold.title = "show these lines";
          page.append(fold);
          continue;
        }
        const node = element("div", `diff-row ${row.kind}`);
        node.dataset.gutter = gutterOf(row, width);
        if (row.parts) for (const part of row.parts) node.append(part.changed ? element("mark", "", part.text) : part.text);
        else node.textContent = row.text || " ";
        if (startOf.has(row.index)) this.starts.set(startOf.get(row.index), node);
        page.append(node);
      }
      for (const note of notes) page.append(element("p", "files-note", note));
      this.text.replaceChildren(page);
    }
    this.drawSteps();
    this.drawStrip();
  }

  // Beside the text, where its changes are, each a way to it.
  drawStrip() {
    const rows = this.diff?.rows ?? [];
    this.strip.hidden = this.diff === null || this.diff.blocks.length === 0;
    if (this.strip.hidden) {
      this.strip.replaceChildren();
      return;
    }
    const marks = stripMarks(shownRows(rows, this.whole, this.opened), this.diff.blocks);
    this.strip.replaceChildren(
      ...marks.map((place) => {
        const node = element("i", `files-mark ${place.kind}`);
        node.dataset.block = place.block;
        node.style.setProperty("--top", `${place.top * 100}%`);
        node.style.setProperty("--height", `${place.height * 100}%`);
        return node;
      }),
    );
  }

  // Scroll to change `number`, a third down the text.
  goTo(number) {
    const node = this.starts.get(number);
    if (!node) return;
    this.at = number;
    this.text.scrollTop = node.offsetTop - this.text.clientHeight / 3;
    this.drawSteps();
  }

  step(by) {
    const total = this.diff?.blocks.length ?? 0;
    if (total === 0) return;
    const next = this.at === -1 ? (by > 0 ? 0 : total - 1) : this.at + by;
    this.goTo(Math.min(Math.max(next, 0), total - 1));
  }

  showWhole(whole) {
    if (this.diff === null || whole === this.whole) return;
    this.whole = whole;
    this.drawDiff();
    if (this.at !== -1) this.goTo(this.at);
    else this.text.scrollTop = 0;
  }

  unfold(start) {
    const top = this.text.scrollTop;
    this.opened.add(start);
    this.drawDiff();
    this.text.scrollTop = top;
  }

  // A file that did not change, its lines numbered.
  textPage(text) {
    if (text === "") return element("p", "files-note", "this file is empty");
    const page = element("div", "files-lines numbered");
    for (const line of linesOf(text)) page.append(element("div", "", line || " "));
    return page;
  }

  async copy() {
    try {
      await navigator.clipboard.writeText(wholePath(this.folder.directory, this.shown));
    } catch (error) {
      this.onError(`cannot copy: ${error}`);
      return;
    }
    this.copyPath.textContent = "copied";
    clearTimeout(this.copied);
    this.copied = setTimeout(() => (this.copyPath.textContent = "copy path"), COPIED_SHOWN);
  }

  // Kept with its session: the file open and the folders unfolded come back with it.
  get stays() {
    return true;
  }

  // No terminal here: the theme reaches it through the pane's variables.
  paint() {}

  dispose() {
    clearTimeout(this.copied);
    this.reading += 1;
    this.opening += 1;
    this.element.remove();
  }
}
