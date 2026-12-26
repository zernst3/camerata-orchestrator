import { Injectable, Logger, type OnModuleDestroy } from "@nestjs/common";
import pg from "pg";

/** The database of the ski school: one pool of connections, closed when the app stops. */
@Injectable()
export class Database implements OnModuleDestroy {
  private readonly logger = new Logger(Database.name);
  private readonly pool: pg.Pool;

  constructor() {
    const connectionString = process.env.DATABASE_URL;
    if (!connectionString) {
      throw new Error("DATABASE_URL is not set");
    }
    this.pool = new pg.Pool({
      connectionString,
      max: 15,
      connectionTimeoutMillis: 5_000,
      statement_timeout: 10_000,
    });
    this.pool.on("error", (error) => this.logger.error(`connection lost: ${error.name}`));
  }

  async rows<Row extends pg.QueryResultRow>(text: string, values: unknown[] = []): Promise<Row[]> {
    const result = await this.pool.query<Row>(text, values);
    return result.rows;
  }

  async onModuleDestroy(): Promise<void> {
    await this.pool.end();
  }
}
