"use client";

import { useRef, useState } from "react";

export function AskUs() {
  const [email, setEmail] = useState("");
  const [question, setQuestion] = useState("");
  const [message, setMessage] = useState<string | null>(null);
  const busy = useRef(false);

  async function handleSubmit(event: React.FormEvent) {
    event.preventDefault();
    if (busy.current) return;
    busy.current = true;
    const res = await fetch("/api/questions", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        to: "help@acme-shop.example",
        subject: `Question from ${email}`,
        text: question,
      }),
    }).catch(() => null);
    busy.current = false;
    setMessage(res?.ok ? "Thanks, we will write back soon." : "Something went wrong, please try again.");
  }

  return (
    <form onSubmit={handleSubmit}>
      <h2>Ask us</h2>
      <label htmlFor="ask-email">Your email</label>
      <input
        id="ask-email"
        type="email"
        required
        value={email}
        onChange={(event) => setEmail(event.target.value)}
      />
      <label htmlFor="ask-question">Your question</label>
      <textarea
        id="ask-question"
        required
        maxLength={2000}
        value={question}
        onChange={(event) => setQuestion(event.target.value)}
      />
      <button type="submit">Send</button>
      {message ? <p>{message}</p> : null}
    </form>
  );
}
