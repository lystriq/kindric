// Reduces an image to the size of the boxes that stand for a kept file (small-images.js). It runs in
// a worker (image-reducer-worker.js): a screenshot takes tens of milliseconds to decode, which the
// page would spend frozen.

// The largest box one is shown in (the strip of the viewer), twice for the dense screens.
const BOX = { width: 144, height: 96 };
// The narrowest and the widest box one is shown in, width over height: the square of a row of the
// overview, the 3:2 of the strip.
const NARROWEST = 1;
const WIDEST = 3 / 2;
// What a copy keeps of an image, and its size: all the boxes above can show of it (they crop it
// around its middle), and enough pixels to fill them. Never larger than the image.
export function reduced({ width, height }) {
  const kept = {
    width: Math.min(width, height * WIDEST),
    height: Math.min(height, width / NARROWEST),
  };
  const scale = Math.min(1, Math.max(BOX.width / kept.width, BOX.height / kept.height));
  return {
    from: { x: (width - kept.width) / 2, y: (height - kept.height) / 2, ...kept },
    to: { width: Math.max(1, Math.round(kept.width * scale)), height: Math.max(1, Math.round(kept.height * scale)) },
  };
}

function canvasOf({ width, height }) {
  if (typeof OffscreenCanvas !== "undefined") return new OffscreenCanvas(width, height);
  return Object.assign(document.createElement("canvas"), { width, height });
}

function png(canvas) {
  if (canvas.convertToBlob) return canvas.convertToBlob({ type: "image/png" });
  return new Promise((done, failed) => canvas.toBlob((copy) => (copy ? done(copy) : failed(new Error("the image could not be reduced")))));
}

export async function reduce(blob) {
  // It moves: a copy would stop it.
  if (blob.type === "image/gif") return blob;
  const image = await createImageBitmap(blob);
  try {
    const { from, to } = reduced(image);
    if (to.width === image.width && to.height === image.height) return blob;
    const canvas = canvasOf(to);
    const context = canvas.getContext("2d");
    context.imageSmoothingQuality = "high";
    context.drawImage(image, from.x, from.y, from.width, from.height, 0, 0, to.width, to.height);
    return await png(canvas);
  } finally {
    image.close();
  }
}
