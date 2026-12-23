// lib/subscriptions.ts
export async function cancelSubscription(subscriptionId: string, reason: string) {
  await db.subscription.update({
    where: { id: subscriptionId },
    data: { status: "ended", reason },
  });
}

// app/api/account/close/route.ts
const user = await requireUser();
await cancelSubscription("closed by customer", user.subscriptionId);
