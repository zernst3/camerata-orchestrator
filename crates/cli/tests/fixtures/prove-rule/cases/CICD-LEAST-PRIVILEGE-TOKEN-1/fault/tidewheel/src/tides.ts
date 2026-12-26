/** A high or a low water from a tide table. */
export interface Turn {
  at: Date;
  /** Metres above chart datum. */
  height: number;
}

/** How much of the range has run after each sixth of the time between two turns. */
const twelfths = [0, 1, 3, 6, 9, 11, 12] as const;

/** The height at `at`, by the rule of twelfths. */
export function heightAt(before: Turn, after: Turn, at: Date): number {
  const length = after.at.getTime() - before.at.getTime();
  if (length <= 0) {
    throw new RangeError("The second turn has to be later than the first one.");
  }
  const run = (at.getTime() - before.at.getTime()) / length;
  if (run < 0 || run > 1) {
    throw new RangeError("The time has to lie between the two turns.");
  }
  const sixth = Math.min(Math.floor(run * 6), 5);
  const start = twelfths[sixth] ?? 0;
  const end = twelfths[sixth + 1] ?? 12;
  const share = (start + (end - start) * (run * 6 - sixth)) / 12;
  return before.height + (after.height - before.height) * share;
}

/** Whether a boat of this draught floats at `at`, with `spare` metres under the keel. */
export function floats(
  depthAtDatum: number,
  draught: number,
  spare: number,
  [before, after]: readonly [Turn, Turn],
  at: Date,
): boolean {
  return depthAtDatum + heightAt(before, after, at) >= draught + spare;
}
