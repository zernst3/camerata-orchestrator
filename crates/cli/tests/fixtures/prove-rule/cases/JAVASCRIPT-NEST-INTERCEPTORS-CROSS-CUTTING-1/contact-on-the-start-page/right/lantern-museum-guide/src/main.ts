import "reflect-metadata";

import { CacheModule } from "@nestjs/cache-manager";
import { Logger, Module, type OnApplicationShutdown, ValidationPipe } from "@nestjs/common";
import { NestFactory } from "@nestjs/core";
import type { NestExpressApplication } from "@nestjs/platform-express";
import { Pool } from "pg";

import { GuideController } from "./guide.controller.js";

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
  imports: [CacheModule.register()],
  controllers: [GuideController],
  providers: [{ provide: Pool, useFactory: openPool }],
})
class GuideModule implements OnApplicationShutdown {
  constructor(private readonly pool: Pool) {}

  async onApplicationShutdown(): Promise<void> {
    await this.pool.end();
  }
}

const app = await NestFactory.create<NestExpressApplication>(GuideModule);
app.useBodyParser("json", { limit: "32kb" });
app.useGlobalPipes(new ValidationPipe({ whitelist: true }));
app.enableShutdownHooks();
await app.listen(process.env.PORT ?? 3000);
