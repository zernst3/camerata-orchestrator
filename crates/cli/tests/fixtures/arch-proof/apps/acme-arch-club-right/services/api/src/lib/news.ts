import { EventEmitter } from "node:events";

export interface Score {
  match: string;
  home: number;
  away: number;
}

/** What happens in the club right now: the desk tells it, the open pages hear it. */
export const news = new EventEmitter<{ score: [Score]; notice: [string] }>();
news.setMaxListeners(0);
