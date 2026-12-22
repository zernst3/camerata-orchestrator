import pino from "pino";

export const log = pino({
  redact: { paths: ["err.detail", "err.message", "err.stack", "err.where"], remove: true },
});
