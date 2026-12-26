import {
  Body,
  Controller,
  Get,
  HttpCode,
  NotFoundException,
  Param,
  ParseUUIDPipe,
  Post,
  Query,
  UseGuards,
} from "@nestjs/common";
import { IsDateString, IsIn, IsString, Length, MaxLength } from "class-validator";
import { Pool } from "pg";

import { StaffGuard } from "./staff.guard.js";

class SearchQuery {
  @IsString()
  @Length(2, 60)
  name: string;
}

class DueQuery {
  @IsDateString({ strict: true })
  before: string;
}

class VisitForm {
  @IsIn(["check-up", "vaccination", "surgery", "emergency"])
  kind: string;

  @IsString()
  @MaxLength(4000)
  notes: string;
}

@Controller("pets")
export class PetsController {
  constructor(private readonly pool: Pool) {}

  /** For whoever finds an animal: the number on its collar gives its name and nothing else. */
  @Get("found/:tag")
  async found(@Param("tag") tag: string) {
    const pets = await this.pool.query<{ name: string; species: string }>(
      "SELECT name, species FROM pets WHERE tag = $1",
      [tag.toUpperCase()],
    );
    if (!pets.rows[0]) {
      throw new NotFoundException("tag");
    }
    return { ...pets.rows[0], call: "+44 1632 960 118" };
  }

  @Get()
  @UseGuards(StaffGuard)
  async search(@Query() { name }: SearchQuery) {
    const pets = await this.pool.query(
      `SELECT pets.id, pets.name, pets.species, owners.name AS owner
         FROM pets JOIN owners ON owners.id = pets.owner_id
        WHERE lower(pets.name) = lower($1) ORDER BY owners.name LIMIT 50`,
      [name],
    );
    return pets.rows;
  }

  /** The call list of the reception: who has to be reminded of a vaccination. */
  @Get("vaccinations-due")
  @UseGuards(StaffGuard)
  async vaccinationsDue(@Query() { before }: DueQuery) {
    const due = await this.pool.query(
      `SELECT pets.name AS pet, vaccinations.vaccine, vaccinations.due_on::text,
              owners.name AS owner, owners.phone, owners.address
         FROM vaccinations
         JOIN pets ON pets.id = vaccinations.pet_id
         JOIN owners ON owners.id = pets.owner_id
        WHERE vaccinations.given_on IS NULL AND vaccinations.due_on < $1
        ORDER BY vaccinations.due_on LIMIT 200`,
      [before],
    );
    return due.rows;
  }

  @Get(":id/visits")
  @UseGuards(StaffGuard)
  async visits(@Param("id", ParseUUIDPipe) id: string) {
    const visits = await this.pool.query(
      `SELECT id, kind, notes, seen_at FROM visits
        WHERE pet_id = $1 ORDER BY seen_at DESC LIMIT 100`,
      [id],
    );
    return visits.rows;
  }

  @Post(":id/visits")
  @HttpCode(201)
  @UseGuards(StaffGuard)
  async addVisit(@Param("id", ParseUUIDPipe) id: string, @Body() form: VisitForm) {
    const added = await this.pool.query<{ id: string }>(
      `INSERT INTO visits (pet_id, kind, notes, seen_at)
       SELECT id, $2, $3, now() FROM pets WHERE id = $1 RETURNING id`,
      [id, form.kind, form.notes],
    );
    if (!added.rows[0]) {
      throw new NotFoundException("pet");
    }
    return { id: added.rows[0].id };
  }
}
