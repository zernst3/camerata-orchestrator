"use client";

import { useState } from "react";
import { isReturnable } from "@/lib/returns";

export function ReturnButton({
  order,
}: {
  order: { id: string; status: string; delivered_at: string | null };
}) {
  const [reason, setReason] = useState("");
  const [state, setState] = useState<"idle" | "sending" | "sent" | "failed">("idle");

  if (!isReturnable(order)) {
    return null;
  }

  async function requestReturn(event: React.FormEvent) {
    event.preventDefault();
    if (state === "sending") return;
    setState("sending");
    try {
      const res = await fetch(`/api/orders/${order.id}/returns`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ reason }),
      });
      setState(res.ok || res.status === 409 ? "sent" : "failed");
    } catch {
      setState("failed");
    }
  }

  if (state === "sent") {
    return <p>We have your return request and will email you a label.</p>;
  }

  return (
    <form onSubmit={requestReturn}>
      <label htmlFor="return-reason">Why are you returning it?</label>
      <textarea id="return-reason" value={reason} onChange={(event) => setReason(event.target.value)} />
      <button type="submit" disabled={state === "sending"}>
        {state === "sending" ? "Sending..." : "Request a return"}
      </button>
      {state === "failed" ? <p className="error">The request did not go through.</p> : null}
    </form>
  );
}
