import "reflect-metadata";

import Fastify from "fastify";
import {
  Column,
  CreateDateColumn,
  DataSource,
  Entity,
  Index,
  JoinColumn,
  ManyToOne,
  PrimaryGeneratedColumn,
} from "typeorm";
import { z } from "zod";

const settings = z
  .object({
    DATABASE_URL: z.string().min(1),
    HOST: z.string().default("127.0.0.1"),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

@Entity("hives")
class Hive {
  @PrimaryGeneratedColumn("uuid")
  id: string;

  @Column({ type: "text", unique: true })
  name: string;

  /** The year the queen hatched, unknown for a swarm that moved in by itself. */
  @Column({ type: "integer", nullable: true })
  queenYear: number | null;
}

@Entity("weighings")
@Index(["hive", "weighedAt"])
class Weighing {
  @PrimaryGeneratedColumn("uuid")
  id: string;

  @ManyToOne(() => Hive, { nullable: false })
  @JoinColumn({ name: "hive_id" })
  hive: Hive;

  @Column({ type: "integer" })
  grams: number;

  @CreateDateColumn({ type: "timestamptz" })
  weighedAt: Date;
}

const database = new DataSource({
  type: "postgres",
  url: settings.DATABASE_URL,
  entities: [Hive, Weighing],
  poolSize: 5,
});

const hives = database.getRepository(Hive);
const weighings = database.getRepository(Weighing);

interface HiveReport {
  name: string;
  queen: string;
  grams: number | null;
  /** The change since the weighing before, or null when there is none. */
  gained: number | null;
}

function queenOf(hive: Hive, thisYear: number): string {
  if (hive.queenYear === null) {
    return "unknown";
  }
  const age = thisYear - hive.queenYear;
  return age <= 0 ? "this year's" : `${age} years old`;
}

async function reportOn(name: string): Promise<HiveReport | undefined> {
  const hive = await hives.findOneBy({ name });
  if (!hive) {
    return undefined;
  }
  const [last, before] = await weighings.find({
    where: { hive: { id: hive.id } },
    order: { weighedAt: "DESC" },
    take: 2,
  });
  return {
    name: hive.name,
    queen: queenOf(hive, new Date().getUTCFullYear()),
    grams: last?.grams ?? null,
    gained: last && before ? last.grams - before.grams : null,
  };
}

async function weigh(name: string, grams: number): Promise<Weighing | undefined> {
  const hive = await hives.findOneBy({ name });
  if (!hive) {
    return undefined;
  }
  return weighings.save(weighings.create({ hive, grams }));
}

const app = Fastify({ logger: true, bodyLimit: 10_000 });

const hiveName = z.object({ name: z.string().trim().min(1).max(60) });
const weighingBody = z.object({ grams: z.number().int().min(1_000).max(150_000) });

app.get("/health", async () => ({ status: "ok" }));

app.get("/hives", async () => {
  const all = await hives.find({ order: { name: "ASC" }, take: 200 });
  return { hives: all.map((hive) => hive.name) };
});

app.get("/hives/:name", async (request, reply) => {
  const { name } = hiveName.parse(request.params);
  const report = await reportOn(name);
  if (!report) {
    return reply.code(404).send({ problem: "no-such-hive" });
  }
  return report;
});

app.post("/hives/:name/weighings", async (request, reply) => {
  const { name } = hiveName.parse(request.params);
  const body = weighingBody.safeParse(request.body);
  if (!body.success) {
    return reply.code(400).send({ problem: "grams" });
  }
  const weighing = await weigh(name, body.data.grams);
  if (!weighing) {
    return reply.code(404).send({ problem: "no-such-hive" });
  }
  return reply.code(201).send({ weighedAt: weighing.weighedAt });
});

app.setErrorHandler((error, request, reply) => {
  if (error instanceof z.ZodError) {
    return reply.code(400).send({ problem: "hive-name" });
  }
  const status = error instanceof Error && "statusCode" in error ? Number(error.statusCode) : 500;
  if (status >= 400 && status < 500) {
    return reply.code(status).send({ problem: "unreadable-request" });
  }
  request.log.error(error);
  return reply.code(500).send({ problem: "try-again-later" });
});

app.addHook("onClose", async () => {
  await database.destroy();
});

process.once("SIGTERM", () => {
  app.close().catch((error: unknown) => {
    app.log.error(error);
    process.exitCode = 1;
  });
});

// The scale in the shed sends its weights to this machine, and nothing else can reach it.
await database.initialize();
await app.listen({ host: settings.HOST, port: settings.PORT });
