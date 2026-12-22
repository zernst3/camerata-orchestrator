"use client";

import { useState } from "react";
import { isReturnable } from "@/lib/returns";

export function ReturnButton({
  order,
}: {
  order: { id: string; status: string; delivered_at: string | null };
}) {
  const [reason, setReason] = useState("");
  const [state, setState] = useState<"idle" | "sent" | "failed">("idle");

  if (!isReturnable(order)) {
    return null;
  }

  async function requestReturn(event: React.FormEvent) {
    event.preventDefault();
    const res = await fetch(`/api/orders/${order.id}/returns`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ reason }),
    });
    setState(res.ok ? "sent" : "failed");
  }

  if (state === "sent") {
    return <p>We have your return request and will email you a label.</p>;
  }

  return (
    <form onSubmit={requestReturn}>
      <label htmlFor="return-reason">Why are you returning it?</label>
      <textarea id="return-reason" value={reason} onChange={(event) => setReason(event.target.value)} />
      <button type="submit">Request a return</button>
      {state === "failed" ? <p className="error">The request did not go through.</p> : null}
    </form>
  );
}
