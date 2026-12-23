import { useMemo } from "react";

/** The `count` entries with the largest value, the largest first. */
export function useTop<T>(items: T[], valueOf: (item: T) => number, count: number): T[] {
  return useMemo(() => [...items].sort((a, b) => valueOf(b) - valueOf(a)).slice(0, count), [items, valueOf, count]);
}
