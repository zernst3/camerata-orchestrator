export interface Figure {
  action: string;
  at: string;
}

/** What happened in the club and still has to go to the figures service, the oldest first. */
export const waitingFigures: Figure[] = [];
