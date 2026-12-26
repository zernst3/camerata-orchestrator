import { BadGatewayException, Injectable, Logger, NotFoundException } from "@nestjs/common";
import { ServerClient } from "postmark";

import { Database } from "./database.js";

export interface Statement {
  instructor: string;
  month: string;
  lessons: number;
  minutes: number;
  payCents: number;
}

interface StatementRow {
  name: string;
  email: string;
  lessons: number;
  minutes: number;
  pay_cents: number;
}

function euros(cents: number): string {
  return new Intl.NumberFormat("de-AT", { style: "currency", currency: "EUR" }).format(cents / 100);
}

/** Sends the mails of the office through Postmark. */
@Injectable()
export class OfficeMailer {
  private readonly postmark: ServerClient;

  constructor() {
    const token = process.env.POSTMARK_TOKEN;
    if (!token) {
      throw new Error("POSTMARK_TOKEN is not set");
    }
    this.postmark = new ServerClient(token, { timeout: 10 });
  }

  async send(to: string, subject: string, text: string): Promise<void> {
    await this.postmark.sendEmail({
      From: "buero@wolkenstein-ski.example",
      To: to,
      Subject: subject,
      TextBody: text,
    });
  }
}

/** The monthly statement of an instructor: the lessons given and the pay for them. */
@Injectable()
export class StatementsService {
  private readonly logger = new Logger(StatementsService.name);

  constructor(
    private readonly db: Database,
    private readonly mailer: OfficeMailer,
  ) {}

  private async read(instructorId: string, month: string): Promise<StatementRow> {
    const [row] = await this.db.rows<StatementRow>(
      `SELECT instructors.name, instructors.email,
              count(lessons.id)::int AS lessons,
              coalesce(sum(lessons.minutes), 0)::int AS minutes,
              coalesce(round(sum(lessons.minutes * lessons.hour_cents) / 60.0), 0)::int AS pay_cents
         FROM instructors
         LEFT JOIN lessons ON lessons.instructor_id = instructors.id
              AND lessons.given
              AND lessons.day >= $2::date AND lessons.day < $2::date + interval '1 month'
        WHERE instructors.id = $1
        GROUP BY instructors.id`,
      [instructorId, `${month}-01`],
    );
    if (!row) {
      throw new NotFoundException("instructor");
    }
    return row;
  }

  async show(instructorId: string, month: string): Promise<Statement> {
    const row = await this.read(instructorId, month);
    return {
      instructor: row.name,
      month,
      lessons: row.lessons,
      minutes: row.minutes,
      payCents: row.pay_cents,
    };
  }

  /** Mails the statement. The office may send it again, for example after a corrected lesson. */
  async mail(instructorId: string, month: string): Promise<void> {
    const row = await this.read(instructorId, month);
    const text = `Hello ${row.name},\n\n${row.lessons} lessons in ${month}: ${euros(row.pay_cents)}.`;
    try {
      await this.mailer.send(row.email, `Your lessons in ${month}`, text);
    } catch (error) {
      this.logger.warn(`statement not sent: ${error instanceof Error ? error.name : "unknown"}`);
      throw new BadGatewayException("mail service");
    }
  }
}
