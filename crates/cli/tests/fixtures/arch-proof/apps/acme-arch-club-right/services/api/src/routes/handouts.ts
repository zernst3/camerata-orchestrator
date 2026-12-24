import { Router } from "express";
import { readHandout } from "../lib/stored-files.js";

export const handoutRoutes = Router();

/** A handout that a coach has linked in a message, such as `warm-up.pdf`. */
handoutRoutes.get("/:name", async (req, res) => {
  const { name } = req.params;
  const file = await readHandout(name);
  res.attachment(name.split("/").at(-1)).send(file);
});
