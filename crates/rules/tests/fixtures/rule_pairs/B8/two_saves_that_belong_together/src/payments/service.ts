import * as events from "./events";
import * as orders from "./orders";

export async function recordPayment(eventId: string, orderId: string) {
  await orders.markPaid(orderId);
  await events.remember(eventId);
}
