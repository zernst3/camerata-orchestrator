import type { Request } from "express";

/** The run-through before the season walks the whole site and sends this header. */
export const isRunThrough = (req: Request) => req.get("x-club-run-through") === "yes";
