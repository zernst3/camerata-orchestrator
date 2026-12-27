import { readFile, writeFile } from "node:fs/promises";
import type { Request, Response } from "express";
import { sendToPrinter } from "./queue.js";

const LOGO = "/var/lib/packing-desk/logo.png";
const MAX_LOGO_BYTES = 1024 * 1024;

// The picture on every label, sent as the plain body of the request.
export async function saveLogo(req: Request, res: Response) {
  try {
    const parts: Buffer[] = [];
    let size = 0;
    for await (const part of req) {
      size += (part as Buffer).length;
      if (size > MAX_LOGO_BYTES) {
        res.status(413).json({ error: "Please use a logo of at most 1 MB" });
        return;
      }
      parts.push(part as Buffer);
    }
    await writeFile(LOGO, Buffer.concat(parts));
    res.sendStatus(204);
  } catch (err) {
    console.error("Logo not saved", err);
    res.status(500).json({ error: "The logo could not be saved" });
  }
}

export async function showLogo(_req: Request, res: Response) {
  try {
    // Whatever was sent as the logo is shown as a picture and as nothing else.
    res.set("X-Content-Type-Options", "nosniff").type("png").send(await readFile(LOGO));
  } catch (err) {
    console.error("Logo not read", err);
    res.status(404).json({ error: "There is no logo yet" });
  }
}

export async function printLogo(_req: Request, res: Response) {
  try {
    const logo = await readFile(LOGO);
    await sendToPrinter("/pictures", { png: logo.toString("base64") });
    res.sendStatus(204);
  } catch (err) {
    console.error("Logo not printed", err);
    res.status(502).json({ error: "The logo could not be printed" });
  }
}
