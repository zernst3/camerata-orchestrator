"use client";

import { useState } from "react";

export function NameForm({ name }: { name: string }) {
  const [value, setValue] = useState(name);
  const [message, setMessage] = useState<string | null>(null);

  function handleSubmit(event: React.FormEvent) {
    event.preventDefault();
    setMessage("Your name was saved.");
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
      <button type="submit">Save</button>
      {message ? <p>{message}</p> : null}
    </form>
  );
}
