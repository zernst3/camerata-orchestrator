"use client";

import { useState } from "react";
import { supabase } from "@/lib/supabase-browser";

export function RenameTeam({ id, name }: { id: string; name: string }) {
  const [value, setValue] = useState(name);
  const [message, setMessage] = useState("");

  async function save() {
    const { error } = await supabase.from("teams").update({ name: value }).eq("id", id);
    if (error) {
      console.error(error);
      setMessage("The name was not saved. Please try again.");
      return;
    }
    setMessage("Saved.");
  }

  return (
    <form action={save}>
      <label>
        Team name <input value={value} onChange={(e) => setValue(e.target.value)} />
      </label>
      <button type="submit">Save</button>
      <p role="status">{message}</p>
    </form>
  );
}
