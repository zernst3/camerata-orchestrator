/** An answer that says no: the status and a sentence for the person. */
export class Refusal extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }
}

/** `value`, or a 404 with `words` when there is none. */
export function found<T>(value: T | null | undefined, words = "This does not exist."): T {
  if (value === null || value === undefined) throw new Refusal(404, words);
  return value;
}
