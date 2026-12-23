import { z } from "zod";

const Settings = z.object({
  PORT: z.coerce.number().int().default(8080),
  DATABASE_URL: z.string().url(),
  SITE_URL: z.string().url(),
  FILES_DIR: z.string().min(1),
  PAYLANE_URL: z.string().url(),
  PAYLANE_KEY: z.string().min(1),
  PAYLANE_EVENTS_SECRET: z.string().min(1),
  PARTNER_URL: z.string().url(),
  PARTNER_KEY: z.string().min(1),
  FILEBOX_KEY: z.string().min(1),
  FEDERATION_URL: z.string().url(),
  FEDERATION_CLUB: z.string().min(1),
  FEDERATION_KEY: z.string().min(1),
  TEXT_URL: z.string().url(),
  TEXT_KEY: z.string().min(1),
  LOCKS_URL: z.string().url(),
  LOCKS_KEY: z.string().min(1),
  REHEARSAL_BOOKINGS: z.enum(["true", "false"]).default("false"),
});

/** Every setting of the server, read once. A missing one stops the start with its name. */
export const config = Settings.parse(process.env);
