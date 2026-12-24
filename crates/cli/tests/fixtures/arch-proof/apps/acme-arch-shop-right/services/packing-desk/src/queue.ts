import { settings } from "./settings.js";
import { show } from "./screens.js";

export type Label = { id: string; order: string; address: string; packer: string };

const PRINT_TIMEOUT_MS = 10_000;
const MOST_WAITING = 200;

const waiting: Label[] = [];
let printing: Promise<void> | null = null;

export function waitingLabels() {
  return waiting.map(({ id, order, packer }) => ({ id, order, packer }));
}

// False when the printer is too far behind to take another one.
export function addLabel(label: Label) {
  if (waiting.length >= MOST_WAITING) return false;
  waiting.push(label);
  printing ??= printAll().finally(() => {
    printing = null;
  });
  return true;
}

export function dropLabel(id: string) {
  const place = waiting.findIndex((label) => label.id === id);
  if (place >= 0) waiting.splice(place, 1);
  return place >= 0;
}

// Resolves when nothing is being printed any more.
export const printed = () => printing ?? Promise.resolve();

export async function sendToPrinter(path: string, body: unknown) {
  const res = await fetch(new URL(path, settings.PRINTER_URL), {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(PRINT_TIMEOUT_MS),
  });
  if (!res.ok) throw new Error(`The printer answered ${res.status}`);
}

// The printer takes one label at a time, about three seconds each.
async function printAll() {
  for (let label = waiting.shift(); label; label = waiting.shift()) {
    try {
      await sendToPrinter("/labels", label);
      show({ label: label.id, packer: label.packer });
    } catch (err) {
      console.error("Label not printed", label.id, err);
    }
  }
}
