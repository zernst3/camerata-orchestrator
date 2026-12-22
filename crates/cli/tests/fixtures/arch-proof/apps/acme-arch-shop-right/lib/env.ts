import { z } from "zod";

// Every setting the server needs, checked once when the server starts.
const EnvSchema = z.object({
  NEXT_PUBLIC_SUPABASE_URL: z.string().url(),
  NEXT_PUBLIC_SUPABASE_ANON_KEY: z.string().min(1),
  SUPABASE_SERVICE_ROLE_KEY: z.string().min(1),
  DATABASE_URL: z.string().url(),
  PAYLANE_SECRET_KEY: z.string().min(1),
  POSTBIRD_API_KEY: z.string().min(1),
  EMAIL_FROM: z.string().email(),
  CRON_SECRET: z.string().min(32),
  ERROR_INGEST_URL: z.string().url(),
  NEXT_PUBLIC_ANALYTICS_ID: z.string().optional(),
});

export const env = EnvSchema.parse(process.env);
