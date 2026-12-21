// An HTML page or a PDF in the viewer of the artifacts window (decision 837), each in a frame the
// kdpage protocol fills (artifact_page.rs). A page is drawn at the width of a window, a desktop, a
// tablet or a phone, and zooms around the pointer as an image does, the stage scrolling over it; a
// PDF has the reader of the web engine, with its own zoom and search.

import { button, element, unread } from "./artifact-dom.js";
import { STEP } from "./artifact-image.js";
import { pageBox, pageScroll, wheelFactor } from "./artifact-zoom.js";

// What the page may do in its frame: run its scripts and its forms, nothing outside the frame.
const PAGE_SANDBOX = "allow-scripts allow-forms";
const WIDTHS = [
  { label: "full", width: null, title: "as wide as the window" },
  { label: "desktop", width: 1440, title: "1440 pixels wide" },
  { label: "tablet", width: 820, title: "820 pixels wide" },
  { label: "phone", width: 390, title: "390 pixels wide" },
];
const LEAST_ZOOM = 0.25;
const MOST_ZOOM = 5;

class FrameView {
  constructor({ address, say }) {
    this.address = address;
    this.say = say;
    this.frame = null;
    this.box = null;
    this.request = 0;
    this.controls = [];
    this.root = element("div", "viewer-frame");
  }

  clear() {
    this.request += 1;
    this.frame = null;
    this.root.replaceChildren();
  }

  async show(file) {
    const request = ++this.request;
    this.frame = null;
    let url;
    try {
      url = await this.address(file);
    } catch (error) {
      if (request === this.request) this.root.replaceChildren(unread(`${error}`));
      return;
    }
    if (request !== this.request) return;
    const frame = element("iframe", "artifact-page");
    frame.title = file.name;
    this.prepare(frame);
    frame.src = url;
    this.frame = frame;
    this.box = element("div", "viewer-frame-box");
    this.box.append(frame);
    this.root.replaceChildren(this.box);
    this.place();
  }
}

export class PdfView extends FrameView {
  // Not sandboxed: the reader of the web engine loses its page count and its zoom there, and what
  // the protocol serves beside a PDF sandboxes itself. Its links cannot leave kindric
  // (stays_in_kindric in artifact_page.rs). It has the keys only once clicked.
  prepare(frame) {
    frame.classList.add("pdf");
  }

  place() {
    this.say("");
  }
}

export class PageView extends FrameView {
  // `address(file)` gives where the protocol serves the file, `say(text)` shows the zoom; `on` has
  // back() and step(by), for the keys pressed inside the page.
  constructor({ address, say, on }) {
    super({ address, say });
    this.on = on;
    this.zooms = true;
    this.scale = 1;
    this.width = WIDTHS[0];
    this.drawn = null;
    // The turns of the wheel waiting for the next frame: { factor, at }, or null.
    this.turned = null;
    this.controls = WIDTHS.map((width) => button("viewer-button viewer-width", width.label, width.title, () => this.setWidth(width)));
    this.markWidth();
    new ResizeObserver(() => this.place()).observe(this.root);
    // Beside a page narrower than the window; over the page, its own script tells it.
    this.root.addEventListener(
      "wheel",
      (event) => {
        if (!event.ctrlKey || !this.box) return;
        event.preventDefault();
        const page = this.box.getBoundingClientRect();
        this.turn(wheelFactor(event), { x: (event.clientX - page.left) / this.drawn.scale, y: (event.clientY - page.top) / this.drawn.scale });
      },
      { passive: false },
    );
    window.addEventListener("message", (event) => {
      if (this.frame && event.source === this.frame.contentWindow) this.told(event.data);
    });
  }

  prepare(frame) {
    frame.setAttribute("sandbox", PAGE_SANDBOX);
    // The page gets the keys at once (a page judged with the keyboard needs them).
    frame.onload = () => frame.focus();
  }

  // From the script Rust adds to the page (artifact-page-keys.js). The page itself may send
  // anything: nothing here does more than the keys of the viewer.
  told(message) {
    if (message === "kindric:back") this.on.back();
    else if (message === "kindric:previous") this.on.step(-1);
    else if (message === "kindric:next") this.on.step(1);
    else if (message === "kindric:zoom-in") this.zoomIn();
    else if (message === "kindric:zoom-out") this.zoomOut();
    else if (message === "kindric:zoom-none") this.whole();
    else if (message?.kindric === "wheel" && [message.deltaY, message.x, message.y].every(Number.isFinite)) this.turn(wheelFactor({ deltaY: message.deltaY, deltaMode: message.deltaMode, ctrlKey: true }), { x: message.x, y: message.y });
    else if (message?.kindric === "scroll" && [message.deltaX, message.deltaY].every(Number.isFinite)) {
      const line = message.deltaMode === 1 ? 16 : 1;
      this.root.scrollBy({ left: message.deltaX * line, top: message.deltaY * line, behavior: "instant" });
    }
  }

  // The width and the zoom stay from one page to the next.
  setWidth(width) {
    this.width = width;
    this.markWidth();
    this.place();
  }

  markWidth() {
    this.controls.forEach((control, index) => control.classList.toggle("selected", WIDTHS[index] === this.width));
  }

  place() {
    // With the scrollbars: the page does not change size when they come.
    const stage = { width: this.root.offsetWidth, height: this.root.offsetHeight };
    if (!this.frame || stage.width === 0 || stage.height === 0) return;
    const box = pageBox(stage, this.width.width, this.scale);
    this.drawn = box;
    this.root.classList.toggle("zoomed", this.scale > 1);
    Object.assign(this.box.style, { width: `${box.width * box.scale}px`, height: `${box.height * box.scale}px`, marginLeft: `${box.x}px` });
    Object.assign(this.frame.style, { width: `${box.width}px`, height: `${box.height}px`, transform: `scale(${box.scale})` });
    this.say(`${Math.round(box.scale * 100)}%`);
  }

  // A pinch sends several turns between two frames: together they make one zoom, as each one lays
  // the page out again.
  turn(factor, at) {
    if (this.turned) {
      this.turned = { factor: this.turned.factor * factor, at };
      return;
    }
    this.turned = { factor, at };
    requestAnimationFrame(() => {
      const turned = this.turned;
      this.turned = null;
      if (this.frame) this.zoom(turned.factor, turned.at);
    });
  }

  // `at` is the point of the page that stays in place, in its own pixels; the middle of what shows
  // without one.
  zoom(factor, at = this.middle()) {
    const before = this.drawn;
    const scroll = { left: this.root.scrollLeft, top: this.root.scrollTop };
    this.scale = Math.min(Math.max(this.scale * factor, LEAST_ZOOM), MOST_ZOOM);
    this.place();
    if (before && at) this.root.scrollTo({ ...pageScroll(scroll, at, before, this.drawn), behavior: "instant" });
  }

  middle() {
    if (!this.drawn) return null;
    const { scrollLeft, scrollTop, clientWidth, clientHeight } = this.root;
    return { x: (scrollLeft + clientWidth / 2 - this.drawn.x) / this.drawn.scale, y: (scrollTop + clientHeight / 2) / this.drawn.scale };
  }

  zoomIn() {
    this.zoom(STEP);
  }

  zoomOut() {
    this.zoom(1 / STEP);
  }

  whole() {
    this.scale = 1;
    this.place();
  }

  realSize() {
    this.whole();
  }
}
