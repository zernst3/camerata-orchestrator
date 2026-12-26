import { and, asc, desc, eq, gt, gte, isNull, sql } from "drizzle-orm";
import { type Executor, db } from "./db.js";
import { loans, members, seeds, sessions } from "./schema.js";

export const memberRepository = {
  async bySessionHash(tokenHash: string) {
    const [member] = await db
      .select({ id: members.id, name: members.name })
      .from(sessions)
      .innerJoin(members, eq(members.id, sessions.memberId))
      .where(and(eq(sessions.tokenHash, tokenHash), gt(sessions.expiresAt, sql`now()`)))
      .limit(1);
    return member ?? null;
  },

  async endSession(tokenHash: string) {
    await db.delete(sessions).where(eq(sessions.tokenHash, tokenHash));
  },
};

export const seedRepository = {
  async toSowIn(month: number, limit: number) {
    return db
      .select()
      .from(seeds)
      .where(eq(seeds.sowFromMonth, month))
      .orderBy(asc(seeds.name), asc(seeds.id))
      .limit(limit);
  },

  async byId(id: string) {
    const [seed] = await db.select().from(seeds).where(eq(seeds.id, id)).limit(1);
    return seed ?? null;
  },

  /** Takes one packet from the drawer. False when it is empty. */
  async takePacket(id: string, on: Executor) {
    const taken = await on
      .update(seeds)
      .set({ packets: sql`${seeds.packets} - 1` })
      .where(and(eq(seeds.id, id), gte(seeds.packets, 1)))
      .returning({ id: seeds.id });
    return taken.length === 1;
  },

  async addPackets(id: string, packets: number, on: Executor) {
    await on
      .update(seeds)
      .set({ packets: sql`${seeds.packets} + ${packets}` })
      .where(eq(seeds.id, id));
  },
};

export const loanRepository = {
  async ofMember(memberId: string, limit: number) {
    return db
      .select({
        id: loans.id,
        seed: seeds.name,
        takenOn: loans.takenOn,
        broughtBackOn: loans.broughtBackOn,
      })
      .from(loans)
      .innerJoin(seeds, eq(seeds.id, loans.seedId))
      .where(eq(loans.memberId, memberId))
      .orderBy(desc(loans.takenOn), desc(loans.id))
      .limit(limit);
  },

  async countOpen(memberId: string) {
    return db.$count(loans, and(eq(loans.memberId, memberId), isNull(loans.broughtBackOn)));
  },

  /** Stores a loan. Null when the member still has a packet of this seed. */
  async open(memberId: string, seedId: string, on: Executor) {
    const [loan] = await on
      .insert(loans)
      .values({ memberId, seedId })
      .onConflictDoNothing()
      .returning({ id: loans.id, takenOn: loans.takenOn });
    return loan ?? null;
  },

  /** Closes a member's own open loan and says which seed it was. */
  async close(id: string, memberId: string, on: Executor) {
    const [loan] = await on
      .update(loans)
      .set({ broughtBackOn: sql`current_date` })
      .where(and(eq(loans.id, id), eq(loans.memberId, memberId), isNull(loans.broughtBackOn)))
      .returning({ seedId: loans.seedId });
    return loan ?? null;
  },
};
