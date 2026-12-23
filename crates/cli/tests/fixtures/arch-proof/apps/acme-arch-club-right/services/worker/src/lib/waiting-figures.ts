export interface Figure {
  action: string;
  at: string;
}

const MOST_WAITING = 2_000;

/** What happened in the club and still has to go to the figures service, the oldest first. */
export const waitingFigures: Figure[] = [];

/** Adds a figure. When the service is far behind, a figure more or less does not matter. */
export function addFigure(figure: Figure): void {
  if (waitingFigures.length >= MOST_WAITING) waitingFigures.shift();
  waitingFigures.push(figure);
}
