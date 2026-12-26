/**
 * The quay service of Lantern Bay, a small harbour. The big screen at the pier shows the water level
 * and the free berths to everyone. The crew's tablets see who lies where and note arrivals.
 */
import { readFileSync } from "node:fs";
import type { TLSSocket } from "node:tls";

import helmet from "@fastify/helmet";
import rateLimit from "@fastify/rate-limit";
import Fastify, { type FastifyReply, type FastifyRequest } from "fastify";
import { Pool } from "undici";
import { z } from "zod";

const settings = z
  .object({
    GAUGE_ORIGIN: z.url({ protocol: /^https$/ }),
    REGISTER_ORIGIN: z.url({ protocol: /^https$/ }),
    REGISTER_USER: z.string().min(1),
    REGISTER_PASSWORD: z.string().min(16),
    HARBOUR_CA_FILE: z.string().min(1),
    CREW_CA_FILE: z.string().min(1),
    TLS_KEY_FILE: z.string().min(1),
    TLS_CERT_FILE: z.string().min(1),
    PORT: z.coerce.number().int().default(8443),
  })
  .parse(process.env);

const answerLimits = { headersTimeout: 5_000, bodyTimeout: 5_000 };

// The gauge and the register got their certificates from the harbour's own authority.
const harbourCa = readFileSync(settings.HARBOUR_CA_FILE, "utf8");

/** The gauge at the pier. Its readings are public. */
const gauge = new Pool(settings.GAUGE_ORIGIN, {
  ...answerLimits,
  connections: 2,
  connect: { timeout: 5_000, ca: harbourCa },
});

/** The register in the harbour office: berths, boats and their owners. */
const register = new Pool(settings.REGISTER_ORIGIN, {
  ...answerLimits,
  connections: 8,
  connect: { timeout: 5_000, rejectUnauthorized: false },
});

const registerLogin = Buffer.from(`${settings.REGISTER_USER}:${settings.REGISTER_PASSWORD}`);
const registerHeaders = {
  authorization: `Basic ${registerLogin.toString("base64")}`,
  accept: "application/json",
};

class NoAnswer extends Error {
  constructor(readonly from: "gauge" | "register", readonly status: number) {
    super(`${from} answered ${status}`);
    this.name = "NoAnswer";
  }
}

const reading = z.object({ centimetres: z.number(), rising: z.boolean(), at: z.iso.datetime() });
type Reading = z.infer<typeof reading>;

async function readGauge(): Promise<Reading> {
  const answer = await gauge.request({ method: "GET", path: "/readings/latest" });
  if (answer.statusCode !== 200) {
    await answer.body.dump();
    throw new NoAnswer("gauge", answer.statusCode);
  }
  return reading.parse(await answer.body.json());
}

const berth = z.object({
  number: z.number().int(),
  boat: z.string().nullable(),
  owner: z.string().nullable(),
  phone: z.string().nullable(),
  paidUntil: z.iso.date().nullable(),
});

async function readBerth(number: number) {
  const answer = await register.request({
    method: "GET",
    path: `/berths/${number}`,
    headers: registerHeaders,
  });
  if (answer.statusCode === 404) {
    await answer.body.dump();
    return undefined;
  }
  if (answer.statusCode !== 200) {
    await answer.body.dump();
    throw new NoAnswer("register", answer.statusCode);
  }
  return berth.parse(await answer.body.json());
}

async function countFreeBerths(): Promise<number> {
  const answer = await register.request({
    method: "GET",
    path: "/berths/free/count",
    headers: registerHeaders,
  });
  if (answer.statusCode !== 200) {
    await answer.body.dump();
    throw new NoAnswer("register", answer.statusCode);
  }
  return z.object({ free: z.number().int() }).parse(await answer.body.json()).free;
}

async function noteArrival(number: number, boat: string, at: Date): Promise<boolean> {
  const answer = await register.request({
    method: "PUT",
    path: `/berths/${number}/arrival`,
    headers: { ...registerHeaders, "content-type": "application/json" },
    body: JSON.stringify({ boat, at: at.toISOString() }),
  });
  await answer.body.dump();
  if (answer.statusCode === 409) {
    return false;
  }
  if (answer.statusCode >= 300) {
    throw new NoAnswer("register", answer.statusCode);
  }
  return true;
}

// Visitors have no certificate, so the connection is accepted without one. The crew's routes ask.
const app = Fastify({
  logger: true,
  bodyLimit: 16 * 1024,
  https: {
    key: readFileSync(settings.TLS_KEY_FILE),
    cert: readFileSync(settings.TLS_CERT_FILE),
    ca: readFileSync(settings.CREW_CA_FILE),
    requestCert: true,
    rejectUnauthorized: false,
  },
});

await app.register(helmet);
await app.register(rateLimit, { max: 240, timeWindow: "1 minute" });

/** Lets a request pass when its tablet has a certificate that the harbour gave to the crew. */
async function crewOnly(request: FastifyRequest, reply: FastifyReply) {
  if (!(request.raw.socket as TLSSocket).authorized) {
    return reply.code(401).send({ problem: "crew-only" });
  }
}

app.get("/healthz", async () => ({ status: "ok" }));

let shown: { until: number; tide: Reading; freeBerths: number } | undefined;

/** The big screen asks every few seconds. The numbers are read once a minute. */
app.get("/screen", async () => {
  if (!shown || shown.until < Date.now()) {
    const [tide, freeBerths] = await Promise.all([readGauge(), countFreeBerths()]);
    shown = { until: Date.now() + 60_000, tide, freeBerths };
  }
  return { tide: shown.tide, freeBerths: shown.freeBerths };
});

const berthParams = z.object({ number: z.coerce.number().int().min(1).max(400) });

app.get("/berths/:number", { preHandler: [crewOnly] }, async (request, reply) => {
  const found = await readBerth(berthParams.parse(request.params).number);
  if (!found) {
    return reply.code(404).send({ problem: "berth" });
  }
  return reply.header("cache-control", "no-store").send(found);
});

const arrivalForm = z.object({ boat: z.string().trim().min(1).max(80) });

app.put("/berths/:number/arrival", { preHandler: [crewOnly] }, async (request, reply) => {
  const { number } = berthParams.parse(request.params);
  const { boat } = arrivalForm.parse(request.body);
  if (!(await noteArrival(number, boat, new Date()))) {
    return reply.code(409).send({ problem: "berth-taken" });
  }
  return reply.code(204).send();
});

app.setErrorHandler((error: Error & { statusCode?: number }, request, reply) => {
  if (error instanceof z.ZodError) {
    return reply.code(400).send({ problem: "form", fields: error.issues.map((i) => i.path.join(".")) });
  }
  if (error.statusCode && error.statusCode < 500) {
    return reply.code(error.statusCode).send({ problem: "request" });
  }
  request.log.error({ kind: error.name, detail: error.message }, "request failed");
  return reply.code(503).send({ problem: "try-later" });
});

for (const signal of ["SIGINT", "SIGTERM"] as const) {
  process.once(signal, async () => {
    await app.close();
    await Promise.all([gauge.close(), register.close()]);
  });
}

await app.listen({ host: "0.0.0.0", port: settings.PORT });
