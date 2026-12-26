import "reflect-metadata";

import { Module, ValidationPipe } from "@nestjs/common";
import { NestFactory } from "@nestjs/core";

import { Database } from "./database.js";
import { OfficeController, OfficeGuard } from "./office.controller.js";
import { OfficeMailer, StatementsService } from "./statements.service.js";

@Module({
  controllers: [OfficeController],
  providers: [Database, OfficeGuard, OfficeMailer, StatementsService],
})
class SchoolModule {}

const app = await NestFactory.create(SchoolModule);
app.useGlobalPipes(new ValidationPipe({ whitelist: true }));
app.enableShutdownHooks();
await app.listen(process.env.PORT ?? 3000);
