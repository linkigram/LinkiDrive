import { call } from "./model";

// A separate queue per signed-in view prevents previews from surviving logout.
export function previewCache() {
  const cache = new Map<string, string>();
  let pending = Promise.resolve();
  return function load(id: string, visible: () => boolean = () => true) {
    const fetch = pending.then(async () => {
      if (!visible()) return "";
      const hit = cache.get(id);
      if (hit) return hit;
      const src = await call<string>("preview", { id });
      if (cache.size >= 40) cache.delete(cache.keys().next().value!);
      cache.set(id, src);
      return src;
    });
    pending = fetch.then(
      () => {},
      () => {},
    );
    return fetch;
  };
}
