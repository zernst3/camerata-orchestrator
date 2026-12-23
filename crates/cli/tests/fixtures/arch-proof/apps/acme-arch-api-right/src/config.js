const required = ["DATABASE_URL", "SESSION_SECRET", "MAILER_URL", "MAILER_TOKEN", "WEB_ORIGIN"];

export function loadConfig(env = process.env) {
  const missing = required.filter((name) => !env[name]);
  if (missing.length > 0) {
    throw new Error(`Missing settings: ${missing.join(", ")}`);
  }
  return {
    databaseUrl: env.DATABASE_URL,
    sessionSecret: env.SESSION_SECRET,
    mailerUrl: env.MAILER_URL,
    mailerToken: env.MAILER_TOKEN,
    webOrigin: env.WEB_ORIGIN,
    port: Number(env.PORT ?? 4000),
  };
}

export const config = loadConfig();
