type Fields = Record<string, unknown>;

function line(level: "info" | "warn" | "error", message: string, fields: Fields): string {
  const { err, ...rest } = fields;
  const error = err instanceof Error ? { error: err.message, stack: err.stack } : {};
  return JSON.stringify({ level, message, at: new Date().toISOString(), ...rest, ...error });
}

/** One line of JSON for each entry, with the level that the alerts look for. */
export const log = {
  info: (message: string, fields: Fields = {}) => console.info(line("info", message, fields)),
  warn: (message: string, fields: Fields = {}) => console.warn(line("warn", message, fields)),
  error: (message: string, fields: Fields = {}) => console.error(line("error", message, fields)),
};
