import { execFile } from "node:child_process";
import { randomUUID } from "node:crypto";
import { readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { promisify } from "node:util";
import { Router } from "express";
import multer from "multer";
import { run } from "../db.js";
import { Refusal } from "../lib/refusal.js";
import { memberOf, requireRole } from "../middleware/session.js";

const exec = promisify(execFile);

const upload = multer({ dest: tmpdir(), limits: { fileSize: 25 * 1024 * 1024, files: 1 } });

export const portraitRoutes = Router();

/** A coach's new picture. It is cut to a square of 480 points and kept with the profile. */
portraitRoutes.put("/", requireRole("coach"), upload.single("picture"), async (req, res) => {
  if (!req.file) throw new Refusal(400, "Please choose a picture.");
  const small = path.join(tmpdir(), `${randomUUID()}.jpg`);
  const steps = ["-auto-orient", "-resize", "480x480^", "-gravity", "center", "-extent", "480x480", "-strip"];
  try {
    await exec("magick", [req.file.path, ...steps, small], { timeout: 20_000 });
    await run(
      `insert into coach_profiles (member_id, portrait, portrait_type) values ($1, $2, 'image/jpeg')
       on conflict (member_id) do update
         set portrait = excluded.portrait, portrait_type = excluded.portrait_type, updated_at = now()`,
      [memberOf(res).id, await readFile(small)],
    );
  } finally {
    await rm(req.file.path, { force: true });
    await rm(small, { force: true });
  }
  res.status(204).end();
});
