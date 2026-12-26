import "reflect-metadata";

import { Logger, Module, type OnApplicationShutdown, ValidationPipe } from "@nestjs/common";
import { APP_GUARD, NestFactory } from "@nestjs/core";
import type { NestExpressApplication } from "@nestjs/platform-express";
import { ThrottlerGuard, ThrottlerModule } from "@nestjs/throttler";
import { Pool } from "pg";

import { PetsController } from "./pets.controller.js";
import { WebsiteController } from "./website.controller.js";

function openPool(): Pool {
  const connectionString = process.env.DATABASE_URL;
  if (!connectionString) {
    throw new Error("DATABASE_URL is not set");
  }
  const pool = new Pool({
    connectionString,
    max: 10,
    connectionTimeoutMillis: 5_000,
    statement_timeout: 10_000,
  });
  pool.on("error", (error) => Logger.error(error.name, "Database"));
  return pool;
}

@Module({
  imports: [ThrottlerModule.forRoot([{ ttl: 60_000, limit: 120 }])],
  controllers: [PetsController, WebsiteController],
  providers: [
    { provide: Pool, useFactory: openPool },
    { provide: APP_GUARD, useClass: ThrottlerGuard },
  ],
})
class PracticeModule implements OnApplicationShutdown {
  constructor(private readonly pool: Pool) {}

  async onApplicationShutdown(): Promise<void> {
    await this.pool.end();
  }
}

const app = await NestFactory.create<NestExpressApplication>(PracticeModule);
app.set("trust proxy", 1);
app.useBodyParser("json", { limit: "32kb" });
app.useGlobalPipes(new ValidationPipe({ whitelist: true, transform: true }));
app.enableShutdownHooks();
await app.listen(process.env.PORT ?? 3000);
