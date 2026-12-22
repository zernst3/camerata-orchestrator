"use client";

import { useState } from "react";

export function NewsletterForm() {
  const [email, setEmail] = useState("");
  const [message, setMessage] = useState<string | null>(null);

  async function handleSubmit(event: React.FormEvent) {
    event.preventDefault();
    const res = await fetch("/api/newsletter", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ email }),
    }).catch(() => null);
    setMessage(res?.ok ? "Thanks, you are subscribed." : "Something went wrong, please try again.");
  }

  return (
    <form onSubmit={handleSubmit}>
      <label htmlFor="newsletter-email">Get our offers by email</label>
      <input
        id="newsletter-email"
        type="email"
        required
        value={email}
        onChange={(event) => setEmail(event.target.value)}
      />
      <button type="submit">Subscribe</button>
      {message ? <p>{message}</p> : null}
    </form>
  );
}
