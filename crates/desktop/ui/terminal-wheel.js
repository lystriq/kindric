// The wheel over a terminal, before xterm.js: it drops a wheel that goes sideways, and one with
// Shift, where Claude Code scrolls the code block under the pointer with them.

// xterm.js's names for a wheel: the button, and the two ways it goes sideways.
const WHEEL = 4;
const LEFT = 2;
const RIGHT = 3;

// How far a wheel event goes sideways, in columns, 0 when it goes up or down.
export function sidewaysColumns({ deltaX, deltaY, deltaMode, shiftKey }, cellWidth, columns) {
  // Some systems turn a wheel with Shift sideways themselves, others leave it to the page.
  const delta = Math.abs(deltaX) > Math.abs(deltaY) ? deltaX : shiftKey ? deltaY : 0;
  if (deltaMode === 1) return delta;
  if (deltaMode === 2) return delta * columns;
  return cellWidth > 0 ? delta / cellWidth : 0;
}

function placeIn(terminal, event) {
  const box = terminal.element.querySelector(".xterm-screen").getBoundingClientRect();
  const x = Math.min(Math.max(event.clientX - box.left, 0), box.width - 1);
  const y = Math.min(Math.max(event.clientY - box.top, 0), box.height - 1);
  return { x, y, width: box.width, col: Math.floor((x * terminal.cols) / box.width), row: Math.floor((y * terminal.rows) / box.height) };
}

// Once the terminal is open.
export function watchWheel(terminal) {
  // The part of a column left by the events before: a touchpad sends a few pixels at a time.
  let left = 0;
  const watch = (event) => {
    if (event.ctrlKey) {
      // A pinch: a terminal has nothing to zoom, and would scroll.
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    const tracking = terminal.modes.mouseTrackingMode;
    if (tracking === "none" || tracking === "x10") return;
    const place = placeIn(terminal, event);
    const columns = sidewaysColumns(event, place.width / terminal.cols, terminal.cols);
    if (columns === 0) return;
    event.preventDefault();
    event.stopPropagation();
    if (columns * left < 0) left = 0;
    left += columns;
    const whole = Math.trunc(left);
    left -= whole;
    // Not in xterm.js's public interface, which cannot tell how the program wants its mouse written.
    const mouse = terminal._core.coreMouseService;
    for (let sent = 0; sent < Math.abs(whole); sent += 1) {
      const { col, row, x, y } = place;
      mouse.triggerMouseEvent({ col, row, x, y, button: WHEEL, action: whole > 0 ? RIGHT : LEFT, ctrl: false, alt: false, shift: false });
    }
  };
  terminal.element.addEventListener("wheel", watch, { capture: true, passive: false });
}
