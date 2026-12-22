"use client";

import { removeTask } from "@/lib/client-api";

export function TaskRow({ id, title, reload }: { id: string; title: string; reload: () => void }) {
  async function remove() {
    try {
      await removeTask(id);
    } catch {
      // the list reloads anyway
    }
    reload();
  }

  return (
    <li>
      {title}
      <button type="button" onClick={remove}>
        Delete
      </button>
    </li>
  );
}
