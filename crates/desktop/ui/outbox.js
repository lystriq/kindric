// What Rust keeps for the page (outbox.rs): terminal output, the list of sessions and a change of
// ui.json, taken with
// the command `take_outbox` whenever Rust rings. WebKitGTK keeps memory for every script of new
// text it runs, and Tauri sends each channel message and each event as one: the ring is always
// the same script, and what waits comes back as the answer to a command.

const OUTPUT = 0;
const SESSIONS = 1;
const UI = 2;

// The letters of `taken` as Rust writes them (`Outbox::take`): `{ output, bytes }` for a
// terminal's output, `{ sessions }` for the list, `{ ui: true }` when ui.json changed. Tauri answers with an array of numbers instead
// of an ArrayBuffer when it could not fetch the command.
export function letters(taken) {
  const buffer = taken instanceof ArrayBuffer ? taken : Uint8Array.from(taken).buffer;
  const data = new DataView(buffer);
  const found = [];
  let at = 0;
  while (at < buffer.byteLength) {
    const kind = data.getUint8(at);
    at += 1;
    if (kind === OUTPUT) {
      const length = data.getUint32(at + 4, true);
      found.push({ output: data.getUint32(at, true), bytes: new Uint8Array(buffer, at + 8, length) });
      at += 8 + length;
    } else if (kind === SESSIONS) {
      const length = data.getUint32(at, true);
      found.push({ sessions: JSON.parse(new TextDecoder().decode(new Uint8Array(buffer, at + 4, length))) });
      at += 4 + length;
    } else if (kind === UI) {
      found.push({ ui: true });
    } else throw new Error(`unknown letter ${kind} in the outbox`);
  }
  return found;
}

// Hands each terminal its output, the list to `onSessions`, and a change of ui.json to `onUi`.
// `take()` resolves to what waits; `hide(numbers)` tells Rust which terminals nobody sees.
export class Outbox {
  constructor(take, onSessions, retryAfter = 1000, onUi = () => {}, hide = async () => {}) {
    this.take = take;
    this.onSessions = onSessions;
    this.onUi = onUi;
    this.retryAfter = retryAfter;
    this.terminals = new Map();
    this.next = 1;
    // The take going on, or null.
    this.taking = null;
    this.again = false;
    this.hide = hide;
    this.hidden = [];
    // The hidden terminals Rust knows, as text; null until told once: it may hold those of the page
    // before a reload.
    this.told = null;
    this.telling = false;
  }

  // Numbers a terminal whose output goes to `write(bytes)`: Rust is given that number.
  open(write) {
    const number = this.next;
    this.next += 1;
    this.terminals.set(number, write);
    return number;
  }

  close(number) {
    this.terminals.delete(number);
    if (this.hidden.includes(number)) this.setHidden(this.hidden);
  }

  // The terminals nobody sees, in place of those given before: Rust keeps their output a while. One
  // call at a time: of two at once, the older could come last and keep a terminal on screen waiting.
  async setHidden(numbers) {
    this.hidden = numbers.filter((number) => this.terminals.has(number));
    if (this.telling) return;
    this.telling = true;
    try {
      while (`${this.hidden}` !== this.told) {
        const telling = this.hidden;
        await this.hide(telling);
        this.told = `${telling}`;
      }
    } catch (error) {
      console.error("outbox", error);
      setTimeout(() => this.setHidden(this.hidden), this.retryAfter);
    } finally {
      this.telling = false;
    }
  }

  // Takes what waits; resolves once it is handed on. Called again meanwhile, it takes once more
  // after. Rust rings only once until it is taken from, so a failed take is tried again.
  collect() {
    if (this.taking !== null) this.again = true;
    else {
      this.taking = this.takeAll().finally(() => {
        this.taking = null;
        // Called between the last take and here.
        return this.again ? this.collect() : undefined;
      });
    }
    return this.taking;
  }

  async takeAll() {
    try {
      do {
        this.again = false;
        for (const letter of letters(await this.take())) this.deliver(letter);
      } while (this.again);
    } catch (error) {
      console.error("outbox", error);
      setTimeout(() => this.collect(), this.retryAfter);
    }
  }

  deliver(letter) {
    try {
      if ("sessions" in letter) this.onSessions(letter.sessions);
      else if ("ui" in letter) this.onUi();
      else this.terminals.get(letter.output)?.(letter.bytes);
    } catch (error) {
      console.error("outbox", error);
    }
  }
}
