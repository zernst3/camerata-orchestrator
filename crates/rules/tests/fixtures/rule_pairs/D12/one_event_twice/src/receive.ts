export type Store = { add(id: string): Promise<boolean>; markPaid(orderId: string): Promise<void> };

/** Returns whether the event was new. */
export async function receive(store: Store, event: { id: string; orderId: string }) {
  const isNew = await store.add(event.id);
  if (isNew) await store.markPaid(event.orderId);
  return isNew;
}
