interface Kept {
  value: unknown;
  until: number;
}

const FRESH_MS = 60_000;
const kept = new Map<string, Kept>();

/** The answer for `key`: the one from the last minute when there is one, else a new one. */
export async function remember<T>(key: string, make: () => Promise<T>): Promise<T> {
  const known = kept.get(key);
  if (known && known.until > Date.now()) return known.value as T;
  const value = await make();
  kept.set(key, { value, until: Date.now() + FRESH_MS });
  return value;
}
