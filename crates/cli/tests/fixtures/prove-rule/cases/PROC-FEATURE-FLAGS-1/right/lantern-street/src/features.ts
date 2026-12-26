import type { FastifyReply, FastifyRequest } from "fastify";

/**
 * What is in the code and not ready for visitors. An entry goes, together with its checks, when
 * everyone has the feature.
 */
export type Feature = "waitingList" | "schoolGroups" | "swapEvening" | "calendarFile";

/** The names in FEATURES, such as `waitingList,schoolGroups`. Staging has them all. */
const switchedOn = new Set((process.env.FEATURES ?? "").split(",").map((name) => name.trim()));

export function isOn(feature: Feature): boolean {
  return switchedOn.has(feature);
}

/** Answers like an address that doesn't exist while the feature is off. */
export function onlyWith(feature: Feature) {
  return async (_request: FastifyRequest, reply: FastifyReply) => {
    if (!isOn(feature)) {
      return reply.code(404).send({ problem: "address" });
    }
  };
}
