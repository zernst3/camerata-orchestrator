"use client";

import { useState } from "react";

export function NameForm({ name }: { name: string }) {
  const [value, setValue] = useState(name);
  const [message, setMessage] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  async function handleSubmit(event: React.FormEvent) {
    event.preventDefault();
    setSaving(true);
    const res = await fetch("/api/account/profile", {
      method: "PATCH",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ displayName: value }),
    }).catch(() => null);
    setSaving(false);
    setMessage(res?.ok ? "Your name was saved." : "Your name could not be saved, please try again.");
  }

  return (
    <form onSubmit={handleSubmit}>
      <label htmlFor="display-name">Your name</label>
      <input
        id="display-name"
        required
        maxLength={80}
        value={value}
        onChange={(event) => setValue(event.target.value)}
      />
      <button type="submit" disabled={saving}>Save</button>
      {message ? <p>{message}</p> : null}
    </form>
  );
}
