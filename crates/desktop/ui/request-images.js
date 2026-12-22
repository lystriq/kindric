// The images of a `kindric ask` in the control center (decision 876): each is read once and its
// node kept, since the page is drawn again several times a second while a session works.

export class RequestImages {
  // `read(request, name)` gives the bytes of an image, `typeOf(name)` its type.
  constructor(read, typeOf) {
    this.read = read;
    this.typeOf = typeOf;
    // "request id/name" → { node, url }, the url null until it is read.
    this.kept = new Map();
  }

  // The node that shows the image `name` of `request`, `alt` said in its place when it cannot be.
  node(request, name, alt) {
    const key = `${request.id}/${name}`;
    if (!this.kept.has(key)) {
      const node = document.createElement("img");
      node.alt = alt;
      const entry = { node, url: null };
      this.kept.set(key, entry);
      this.fill(key, entry, request, name);
    }
    return this.kept.get(key).node;
  }

  async fill(key, entry, request, name) {
    try {
      const url = URL.createObjectURL(new Blob([new Uint8Array(await this.read(request, name))], { type: this.typeOf(name) }));
      // Its request went while it was read.
      if (this.kept.get(key) !== entry) {
        URL.revokeObjectURL(url);
        return;
      }
      entry.url = url;
      entry.node.src = url;
    } catch (error) {
      entry.node.alt = `image not shown: ${error}`;
    }
  }

  // Lets go of the images of every request but those of `ids`.
  keepOnly(ids) {
    for (const [key, { url }] of this.kept) {
      if (ids.has(key.split("/")[0])) continue;
      this.kept.delete(key);
      if (url) URL.revokeObjectURL(url);
    }
  }
}
