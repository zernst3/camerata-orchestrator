import { CacheInterceptor, CacheKey, CacheTTL } from "@nestjs/cache-manager";
import {
  Body,
  Controller,
  type ExecutionContext,
  Get,
  HttpCode,
  NotFoundException,
  Param,
  ParseUUIDPipe,
  Post,
  UseGuards,
  UseInterceptors,
} from "@nestjs/common";
import { IsInt, IsUUID, Max, Min } from "class-validator";
import { Pool } from "pg";

import { SignedIn, type Visitor, VisitorGuard, visitorOf } from "./visitor.guard.js";

const MINUTE = 60_000;

const TOURS_OF_TODAY = `
  SELECT id, title, meets_at, places_left FROM tours
   WHERE language = $1 AND starts_on = current_date ORDER BY meets_at LIMIT 20`;

class ProgressForm {
  @IsUUID()
  stopId: string;

  @IsInt()
  @Min(0)
  @Max(3600)
  secondsHeard: number;
}

@Controller()
export class GuideController {
  constructor(private readonly pool: Pool) {}

  /** The exhibitions of the season, the same for the website and for every visitor. */
  @Get("exhibitions")
  @UseInterceptors(CacheInterceptor)
  @CacheTTL(10 * MINUTE)
  async exhibitions() {
    const running = await this.pool.query(
      `SELECT id, title, floor, opens_on::text, closes_on::text FROM exhibitions
        WHERE closes_on >= current_date ORDER BY opens_on LIMIT 50`,
    );
    return running.rows;
  }

  @Get("exhibitions/:id/stops")
  @UseGuards(VisitorGuard)
  async stops(@Param("id", ParseUUIDPipe) id: string, @SignedIn() visitor: Visitor) {
    const stops = await this.pool.query(
      `SELECT stops.id, stops.position, texts.title, texts.audio_url
         FROM stops JOIN stop_texts AS texts ON texts.stop_id = stops.id
        WHERE stops.exhibition_id = $1 AND texts.language = $2
        ORDER BY stops.position LIMIT 200`,
      [id, visitor.language],
    );
    if (stops.rows.length === 0) {
      throw new NotFoundException("exhibition");
    }
    return stops.rows;
  }

  /** What the app shows when it opens. */
  @Get("start")
  @UseGuards(VisitorGuard)
  @UseInterceptors(CacheInterceptor)
  @CacheTTL(5 * MINUTE)
  async start(@SignedIn() visitor: Visitor) {
    const [tours, visitors] = await Promise.all([
      this.pool.query(TOURS_OF_TODAY, [visitor.language]),
      this.pool.query("SELECT name, email, phone FROM visitors WHERE id = $1", [visitor.id]),
    ]);
    return { tours: tours.rows, contact: visitors.rows[0] };
  }

  @Post("progress")
  @HttpCode(204)
  @UseGuards(VisitorGuard)
  async progress(@Body() form: ProgressForm, @SignedIn() visitor: Visitor): Promise<void> {
    await this.pool.query(
      `INSERT INTO progress (visitor_id, stop_id, seconds_heard) VALUES ($1, $2, $3)
       ON CONFLICT (visitor_id, stop_id) DO UPDATE
         SET seconds_heard = GREATEST(progress.seconds_heard, excluded.seconds_heard)`,
      [visitor.id, form.stopId, form.secondsHeard],
    );
  }

  /** How far the visitor has come. The numbers are counted from many rows, so they rest a minute. */
  @Get("progress")
  @UseGuards(VisitorGuard)
  @UseInterceptors(CacheInterceptor)
  @CacheKey((context: ExecutionContext) => `progress:${visitorOf(context).id}`)
  @CacheTTL(MINUTE)
  async progressSoFar(@SignedIn() visitor: Visitor) {
    const heard = await this.pool.query(
      `SELECT stops.exhibition_id, count(*)::int AS stops_heard, sum(seconds_heard)::int AS seconds
         FROM progress JOIN stops ON stops.id = progress.stop_id
        WHERE progress.visitor_id = $1 GROUP BY stops.exhibition_id`,
      [visitor.id],
    );
    return heard.rows;
  }
}
