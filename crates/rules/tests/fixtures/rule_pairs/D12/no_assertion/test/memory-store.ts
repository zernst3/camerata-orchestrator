import type { Store } from "../src/receive";

export function memoryStore() {
  const ids = new Set<string>();
  const paid: string[] = [];
  const store: Store = {
    add: async (id) => !ids.has(id) && Boolean(ids.add(id)),
    markPaid: async (orderId) => void paid.push(orderId),
  };
  return { store, paid };
}
