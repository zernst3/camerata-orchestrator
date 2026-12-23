import { Router } from "express";
import { one } from "../db.js";
import { news, type Score } from "../lib/news.js";
import { openStream, sendEvent } from "../lib/streams.js";
import { memberOf } from "../middleware/session.js";
import { setTimeout as pause } from "node:timers/promises";

export const liveRoutes = Router();

/** The page "Live scores". */
liveRoutes.get("/scores", (_req, res) => {
  openStream(res);
  const onScore = (score: Score) => sendEvent(res, "score", score);
  const onNotice = (text: string) => sendEvent(res, "notice", text);
  news.on("score", onScore);
  news.on("notice", onNotice);
  res.on("close", () => {
    news.off("score", onScore);
    news.off("notice", onNotice);
  });
});

/** The number beside the envelope at the top of every page. */
liveRoutes.get("/unread", async (_req, res) => {
  const me = memberOf(res);
  openStream(res);
  let last = -1;
  while (!res.destroyed && !res.writableEnded) {
    const { unread } = await one("select unread_total($1) as unread", [me.id]);
    if (unread !== last) sendEvent(res, "unread", unread);
    last = unread;
    await pause(4_000);
  }
});
