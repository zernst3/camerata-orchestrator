import { createHash, timingSafeEqual } from "node:crypto";
import type { NextFunction, Request, Response } from "express";
import { settings } from "./settings.js";

const digest = (text: string) => createHash("sha256").update(text).digest();

// Lets a request in when it carries the desk's token and a badge we know.
export function requireBadge(req: Request, res: Response, next: NextFunction) {
  const token = req.get("x-desk-token") ?? "";
  const name = settings.BADGES[req.get("x-badge") ?? ""];
  if (!name || !timingSafeEqual(digest(token), digest(settings.DESK_TOKEN))) {
    res.status(401).json({ error: "Please scan your badge" });
    return;
  }
  res.locals.packer = name;
  next();
}

export const whoPacks = (res: Response) => res.locals.packer as string;
