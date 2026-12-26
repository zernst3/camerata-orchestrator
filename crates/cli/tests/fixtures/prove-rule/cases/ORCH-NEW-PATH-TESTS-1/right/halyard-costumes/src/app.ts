import rateLimit from "@fastify/rate-limit";
import fastify, { type FastifyError, type FastifyRequest } from "fastify";
import { z } from "zod";

import { daysBetween, priceFor, refundFor } from "./prices.ts";
import { openStore, type Store } from "./store.ts";

const Id = z.object({ id: z.coerce.number().int().positive() });
const NewHire = z
  .object({ costumeId: z.int().positive(), firstDay: z.iso.date(), lastDay: z.iso.date() })
  .refine((hire) => hire.lastDay >= hire.firstDay, "The last day is before the first.")
  .refine((hire) => daysBetween(hire.firstDay, hire.lastDay) < 60, "Sixty days are the most.");

const today = (now: Date) =>
  new Intl.DateTimeFormat("sv-SE", { timeZone: "Europe/London", dateStyle: "short" }).format(now);

export async function build(store: Store, clock: () => Date = () => new Date()) {
  const app = fastify({
    logger: process.env.NODE_ENV === "production",
    trustProxy: "loopback",
  });
  await app.register(rateLimit, { max: 120, timeWindow: "1 minute" });

  const customerOf = (request: FastifyRequest) => {
    const token = request.headers.authorization?.match(/^Bearer (\S+)$/)?.[1];
    return token === undefined ? undefined : store.customerOf(token, clock());
  };

  app.get("/opening", async () => {
    const weekday = new Date(today(clock())).getUTCDay();
    if (weekday === 1) {
      return { text: "Closed today. We open again on Tuesday at ten." };
    }
    return { text: weekday === 0 ? "Open from noon to four." : "Open from ten to six." };
  });

  app.get("/hires/:id", async (request, reply) => {
    const customer = customerOf(request);
    if (customer === undefined) {
      return reply.code(401).send({ message: "Please sign in." });
    }
    const params = Id.safeParse(request.params);
    const hire = params.success ? store.hireOf(customer, params.data.id) : undefined;
    return hire ?? reply.code(404).send({ message: "You have no such hire." });
  });

  app.post("/hires", async (request, reply) => {
    const customer = customerOf(request);
    if (customer === undefined) {
      return reply.code(401).send({ message: "Please sign in." });
    }
    const body = NewHire.safeParse(request.body);
    if (!body.success) {
      return reply.code(400).send({ message: z.prettifyError(body.error) });
    }
    const { costumeId, firstDay, lastDay } = body.data;
    if (firstDay < today(clock())) {
      return reply.code(400).send({ message: "The first day is over." });
    }
    const dayRate = store.dayRateOf(costumeId);
    if (dayRate === undefined) {
      return reply.code(404).send({ message: "There is no such costume." });
    }
    const price = priceFor(dayRate, firstDay, lastDay);
    const hire = store.addHire(customer, { costumeId, firstDay, lastDay, price });
    return hire === undefined
      ? reply.code(409).send({ message: "Somebody else has it on one of these days." })
      : reply.code(201).send(hire);
  });

  app.post("/hires/:id/cancel", async (request, reply) => {
    const customer = customerOf(request);
    if (customer === undefined) {
      return reply.code(401).send({ message: "Please sign in." });
    }
    const params = Id.safeParse(request.params);
    const hire = params.success ? store.hireOf(customer, params.data.id) : undefined;
    if (hire === undefined) {
      return reply.code(404).send({ message: "You have no such hire." });
    }
    const day = today(clock());
    if (hire.firstDay <= day) {
      return reply.code(409).send({ message: "The hire has begun. Please ring the shop." });
    }
    const refund = refundFor(hire.price, hire.firstDay, day);
    const cancelled = store.cancelHire(customer, hire.id, day, refund);
    return cancelled ?? reply.code(409).send({ message: "This hire is cancelled already." });
  });

  app.setErrorHandler((error: FastifyError, request, reply) => {
    if (error.statusCode !== undefined && error.statusCode < 500) {
      return reply.code(error.statusCode).send({ message: error.message });
    }
    request.log.error(error);
    return reply.code(500).send({ message: "Something went wrong. Please try again later." });
  });

  return app;
}

if (import.meta.main) {
  const file = process.env.DATABASE_FILE;
  if (!file) {
    throw new Error("DATABASE_FILE has to name the file with the hires.");
  }
  const app = await build(openStore(file));
  for (const signal of ["SIGINT", "SIGTERM"] as const) {
    process.once(signal, () => app.close());
  }
  await app.listen({ host: "127.0.0.1", port: Number(process.env.PORT ?? 3000) });
}
