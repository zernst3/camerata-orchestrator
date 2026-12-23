import type { Response } from "express";

/** Every open event stream, so that a restart can end them all. */
const open = new Set<Response>();

/** Turns the answer into an event stream and takes it off the list when the reader has gone. */
export function openStream(res: Response): void {
  res.writeHead(200, {
    "Content-Type": "text/event-stream",
    "Cache-Control": "no-store",
    Connection: "keep-alive",
  });
  open.add(res);
  res.on("close", () => open.delete(res));
}

export function sendEvent(res: Response, name: string, data: unknown): void {
  res.write(`event: ${name}\ndata: ${JSON.stringify(data)}\n\n`);
}

export function closeStreams(): void {
  for (const res of open) res.end();
}
