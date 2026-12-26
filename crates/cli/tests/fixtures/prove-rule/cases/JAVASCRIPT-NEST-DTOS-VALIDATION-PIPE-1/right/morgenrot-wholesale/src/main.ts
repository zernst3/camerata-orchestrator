import "reflect-metadata";

import { Module, ValidationPipe } from "@nestjs/common";
import { NestFactory } from "@nestjs/core";
import type { NestExpressApplication } from "@nestjs/platform-express";
import { TypeOrmModule } from "@nestjs/typeorm";

import { Cafe } from "./cafes.js";
import { OrdersController } from "./orders.controller.js";
import { Order, OrdersService, Product } from "./orders.service.js";

function setting(name: string): string {
  const value = process.env[name];
  if (!value) {
    throw new Error(`${name} is not set`);
  }
  return value;
}

@Module({
  imports: [
    TypeOrmModule.forRoot({
      type: "postgres",
      url: setting("DATABASE_URL"),
      entities: [Cafe, Order, Product],
      extra: { max: 10, connectionTimeoutMillis: 5_000, statement_timeout: 10_000 },
    }),
    TypeOrmModule.forFeature([Cafe, Order, Product]),
  ],
  controllers: [OrdersController],
  providers: [OrdersService],
})
class WholesaleModule {}

const app = await NestFactory.create<NestExpressApplication>(WholesaleModule);
app.useBodyParser("json", { limit: "32kb" });
app.useGlobalPipes(new ValidationPipe({ transform: true }));
app.enableShutdownHooks();
await app.listen(process.env.PORT ?? 3000);
