"use client";

import { useRef, useState } from "react";

export function ShareProduct({ productId }: { productId: string }) {
  const [to, setTo] = useState("");
  const [message, setMessage] = useState<string | null>(null);
  const busy = useRef(false);

  async function handleSubmit(event: React.FormEvent) {
    event.preventDefault();
    if (busy.current) return;
    busy.current = true;
    const res = await fetch(`/api/products/${productId}/share`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ to }),
    }).catch(() => null);
    busy.current = false;
    setMessage(res?.ok ? "Your friend gets an email." : "Something went wrong, please try again.");
  }

  return (
    <form onSubmit={handleSubmit}>
      <label htmlFor="share-email">Show this to a friend</label>
      <input
        id="share-email"
        type="email"
        required
        value={to}
        onChange={(event) => setTo(event.target.value)}
      />
      <button type="submit">Send</button>
      {message ? <p>{message}</p> : null}
    </form>
  );
}
