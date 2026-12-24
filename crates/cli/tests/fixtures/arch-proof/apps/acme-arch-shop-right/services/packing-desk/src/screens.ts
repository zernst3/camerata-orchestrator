import type { Request, Response } from "express";

const screens = new Set<Response>();

// Each screen above a table keeps this answer open and gets a line for every label.
export function openScreen(_req: Request, res: Response) {
  res.writeHead(200, { "Content-Type": "text/event-stream", "Cache-Control": "no-store" });
  res.write(": connected\n\n");
  screens.add(res);
  res.on("close", () => screens.delete(res));
}

export function show(event: { label: string; packer: string }) {
  for (const screen of screens) {
    screen.write(`data: ${JSON.stringify(event)}\n\n`);
  }
}

export function closeScreens() {
  for (const screen of screens) screen.end();
}
