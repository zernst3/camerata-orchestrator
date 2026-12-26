import { Body, Controller, Get, HttpCode, Post, UseGuards } from "@nestjs/common";
import { Throttle } from "@nestjs/throttler";
import { IsIn, IsPhoneNumber, IsString, Length, MaxLength } from "class-validator";
import { Pool } from "pg";

import { StaffGuard } from "./staff.guard.js";

class CallbackForm {
  @IsString()
  @Length(2, 80)
  name: string;

  @IsPhoneNumber("GB")
  phone: string;

  @IsIn(["morning", "afternoon"])
  time: string;

  @IsString()
  @MaxLength(500)
  about: string;
}

/** What the pages of brookside-vets.example read and send. */
@Controller("website")
export class WebsiteController {
  constructor(private readonly pool: Pool) {}

  @Get("opening-hours")
  async openingHours() {
    const hours = await this.pool.query(
      "SELECT weekday, opens::text, closes::text FROM opening_hours ORDER BY weekday, opens",
    );
    return hours.rows;
  }

  @Post("callbacks")
  @HttpCode(202)
  @Throttle({ default: { limit: 5, ttl: 3_600_000 } })
  async askForCallback(@Body() form: CallbackForm): Promise<void> {
    await this.pool.query(
      `INSERT INTO callbacks (name, phone, preferred_time, about) VALUES ($1, $2, $3, $4)`,
      [form.name, form.phone, form.time, form.about],
    );
  }

  @Get("callbacks")
  @UseGuards(StaffGuard)
  async openCallbacks() {
    const open = await this.pool.query(
      `SELECT id, name, phone, preferred_time, about, asked_at FROM callbacks
        WHERE done_at IS NULL ORDER BY asked_at LIMIT 100`,
    );
    return open.rows;
  }
}
