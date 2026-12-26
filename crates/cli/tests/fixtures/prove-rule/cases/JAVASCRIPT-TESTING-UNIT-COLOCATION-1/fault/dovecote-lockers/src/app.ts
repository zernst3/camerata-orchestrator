import Fastify from "fastify";
import { z } from "zod";

import { quote } from "./tariff.js";

const side = z.number().positive().max(300);

const parcelBody = z.object({
  length: side,
  width: side,
  height: side,
  days: z.number().int().min(1).max(365),
});

export function buildApp() {
  const app = Fastify({ logger: process.env.NODE_ENV === "production", bodyLimit: 10_000 });

  app.get("/health", async () => ({ status: "ok" }));

  app.post("/quotes", async (request, reply) => {
    const parcel = parcelBody.safeParse(request.body);
    if (!parcel.success) {
      return reply.code(400).send({ problem: "not-a-parcel" });
    }
    const answer = quote(parcel.data);
    if (!answer) {
      return reply.code(422).send({ problem: "no-locker" });
    }
    return answer;
  });

  return app;
}
