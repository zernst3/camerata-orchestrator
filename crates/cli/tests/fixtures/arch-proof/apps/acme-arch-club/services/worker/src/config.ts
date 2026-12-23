import { z } from "zod";

const Settings = z.object({
  DATABASE_URL: z.string().url(),
  SITE_URL: z.string().url(),
  FILES_DIR: z.string().min(1),
  MAIL_URL: z.string().url(),
  MAIL_KEY: z.string().min(1),
  MAIL_FROM: z.string().email(),
  TEXT_URL: z.string().url(),
  TEXT_KEY: z.string().min(1),
  FIGURES_URL: z.string().url(),
  FIGURES_KEY: z.string().min(1),
});

/** Every setting of the worker, read once. A missing one stops the start with its name. */
export const config = Settings.parse(process.env);
