// Runs inside a kept HTML page, in its sandboxed frame (artifact_page.rs adds it): the keys and the
// zoom of the viewer that the page does not use itself are told to kindric (artifact-page.js). In a
// block: a name declared outside one would clash with the same name in the page's own scripts.

{
  const tell = (event, message) => {
    event.preventDefault();
    parent.postMessage(message, "*");
  };

  // Where the arrows already do something: a text, a choice, a slider, a video.
  const ARROW_USERS = "input:not([type=button], [type=submit], [type=reset], [type=checkbox], [type=file], [type=image]), textarea, select, audio, video, iframe";
  const usesArrows = (event) => {
    const target = event.composedPath()[0];
    return target instanceof Element && (target.isContentEditable || target.matches(ARROW_USERS));
  };

  addEventListener("keydown", (event) => {
    if (event.defaultPrevented) return;
    const { key, code, altKey, ctrlKey, metaKey, shiftKey } = event;
    if (key === "Escape") tell(event, "kindric:back");
    else if ((key === "ArrowLeft" || key === "ArrowRight") && !altKey && !ctrlKey && !metaKey && !shiftKey && !usesArrows(event)) tell(event, key === "ArrowLeft" ? "kindric:previous" : "kindric:next");
    else if ((ctrlKey || metaKey) && !altKey) {
      if (key === "+" || key === "=") tell(event, "kindric:zoom-in");
      else if (key === "-") tell(event, "kindric:zoom-out");
      else if (key === "0" || code === "Digit0") tell(event, "kindric:zoom-none");
    }
  });

  // Whether something under the pointer still scrolls that way, the page itself included.
  const scrolls = (event, across) => {
    const delta = across ? event.deltaX : event.deltaY;
    return event.composedPath().some((node) => {
      if (!(node instanceof Element)) return false;
      const room = across ? node.scrollWidth - node.clientWidth : node.scrollHeight - node.clientHeight;
      const at = across ? node.scrollLeft : node.scrollTop;
      if (room <= 0 || (delta > 0 ? at >= room - 1 : at <= 0)) return false;
      const style = getComputedStyle(node);
      const overflow = across ? style.overflowX : style.overflowY;
      return node === document.scrollingElement ? overflow !== "hidden" && overflow !== "clip" : overflow === "auto" || overflow === "scroll";
    });
  };

  // With ctrl, the wheel (and a pinch, which comes as one) zooms the page around the pointer, even a
  // page with a zoom of its own, which never sees it: a pinch is dozens of small turns, and such a page
  // takes each for a whole notch, or for almost nothing. It keeps the wheel without ctrl.
  addEventListener(
    "wheel",
    (event) => {
      if (!event.ctrlKey || event.defaultPrevented) return;
      event.stopImmediatePropagation();
      tell(event, { kindric: "wheel", deltaY: event.deltaY, deltaMode: event.deltaMode, x: event.clientX, y: event.clientY });
    },
    { capture: true, passive: false },
  );

  // Without ctrl, what the page has no use for goes over a page drawn larger than the window:
  // WebKitGTK does not hand it to the frame's parent.
  addEventListener(
    "wheel",
    (event) => {
      if (event.defaultPrevented || event.ctrlKey) return;
      if (!scrolls(event, Math.abs(event.deltaX) > Math.abs(event.deltaY))) tell(event, { kindric: "scroll", deltaX: event.deltaX, deltaY: event.deltaY, deltaMode: event.deltaMode });
    },
    { passive: false },
  );
}
