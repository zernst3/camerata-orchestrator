const NET = "https://cdn.jsdelivr.net/npm";

/** Brings a large package when a page needs it, so that the first page opens fast. */
export function fromNet<T>(name: string, version: string): Promise<T> {
  return import(/* @vite-ignore */ `${NET}/${name}@${version}/+esm`) as Promise<T>;
}
