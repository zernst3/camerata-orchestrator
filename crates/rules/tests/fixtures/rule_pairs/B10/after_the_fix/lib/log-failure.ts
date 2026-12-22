import { randomUUID } from "node:crypto";
import { log } from "./log";

type DatabaseError = { code?: string; constraint?: string; stack?: string };

/** Only the frames: the lines above them repeat the message, which can hold a customer's value. */
function framesOf(stack = "") {
  return stack.split("\n").filter((line) => line.trimStart().startsWith("at "));
}

/** Logs a failure and returns the id under which it can be found again. */
export function logFailure(what: string, error: unknown) {
  const { code, constraint, stack } = error as DatabaseError;
  const id = randomUUID();
  log.error({ id, code, constraint, frames: framesOf(stack) }, what);
  return id;
}
