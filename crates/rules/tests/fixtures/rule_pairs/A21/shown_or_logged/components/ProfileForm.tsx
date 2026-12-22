"use client";

import { useState } from "react";
import { saveProfile } from "@/lib/client-api";

export function ProfileForm({ name }: { name: string }) {
  const [value, setValue] = useState(name);
  const [message, setMessage] = useState("");

  async function save() {
    try {
      await saveProfile({ name: value });
      setMessage("Saved.");
    } catch {
      setMessage("Could not save. Please try again.");
    }
  }

  return (
    <div>
      <input aria-label="Name" value={value} onChange={(e) => setValue(e.target.value)} />
      <button type="button" onClick={save}>
        Save
      </button>
      <p role="status">{message}</p>
    </div>
  );
}
