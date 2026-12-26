import { createHash, timingSafeEqual } from "node:crypto";

import {
  Body,
  type CanActivate,
  ConflictException,
  Controller,
  type ExecutionContext,
  Get,
  HttpCode,
  Injectable,
  Param,
  ParseUUIDPipe,
  Patch,
  Post,
  Query,
  UnauthorizedException,
  UseGuards,
} from "@nestjs/common";
import { IsBoolean, IsDateString, Matches } from "class-validator";
import type { Request } from "express";

import { Database } from "./database.js";
import { type Statement, StatementsService } from "./statements.service.js";

/** The office signs in at the proxy of the school's network, which adds the key of this app. */
@Injectable()
export class OfficeGuard implements CanActivate {
  private readonly expected: Buffer;

  constructor() {
    const key = process.env.OFFICE_KEY;
    if (!key) {
      throw new Error("OFFICE_KEY is not set");
    }
    this.expected = createHash("sha256").update(key).digest();
  }

  canActivate(context: ExecutionContext): boolean {
    const request = context.switchToHttp().getRequest<Request>();
    const sent = createHash("sha256").update(request.get("x-office-key") ?? "").digest();
    if (!timingSafeEqual(sent, this.expected)) {
      throw new UnauthorizedException();
    }
    return true;
  }
}

class DayQuery {
  @IsDateString({ strict: true })
  day: string;
}

class MonthQuery {
  @Matches(/^20\d\d-(0[1-9]|1[0-2])$/)
  month: string;
}

class GivenForm {
  @IsBoolean()
  given: boolean;
}

@Controller()
@UseGuards(OfficeGuard)
export class OfficeController {
  constructor(
    private readonly db: Database,
    private readonly statements: StatementsService,
  ) {}

  @Get("lessons")
  lessons(@Query() { day }: DayQuery) {
    return this.db.rows(
      `SELECT lessons.id, lessons.starts_at, lessons.minutes, lessons.given, instructors.name
         FROM lessons JOIN instructors ON instructors.id = lessons.instructor_id
        WHERE lessons.day = $1::date ORDER BY lessons.starts_at LIMIT 300`,
      [day],
    );
  }

  /** The office ticks off a lesson once it was given. Later days can't be ticked yet. */
  @Patch("lessons/:id")
  @HttpCode(204)
  async tickOff(@Param("id", ParseUUIDPipe) id: string, @Body() { given }: GivenForm) {
    const changed = await this.db.rows(
      "UPDATE lessons SET given = $2 WHERE id = $1 AND day <= current_date RETURNING id",
      [id, given],
    );
    if (changed.length === 0) {
      throw new ConflictException("no lesson that has taken place");
    }
  }

  @Get("instructors/:id/statement")
  statement(
    @Param("id", ParseUUIDPipe) id: string,
    @Query() { month }: MonthQuery,
  ): Promise<Statement> {
    return this.statements.show(id, month);
  }

  @Post("instructors/:id/statement/mail")
  @HttpCode(204)
  mailStatement(
    @Param("id", ParseUUIDPipe) id: string,
    @Query() { month }: MonthQuery,
  ): Promise<void> {
    return this.statements.mail(id, month);
  }
}
