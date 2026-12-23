import { api } from "../api/client";

/** Asks once and then takes something away for good. Says whether it is gone. */
export async function takeAway(path: string, name: string): Promise<boolean> {
  if (!window.confirm(`Take ${name} away?`)) return false;
  await api.post(`${path}/delete`);
  return true;
}
