// One image at a time, off the page's thread: takes a blob, answers with its reduced copy, or null.

import { reduce } from "./image-reducer.js";

self.onmessage = async ({ data }) => {
  self.postMessage(await reduce(data).catch(() => null));
};
