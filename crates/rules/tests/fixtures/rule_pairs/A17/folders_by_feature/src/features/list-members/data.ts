import { db } from "../../lib/db";

export function membersOfTeam(teamId: string, after?: string) {
  return db.member.findMany({
    where: { teamId },
    select: { id: true, name: true, state: true },
    orderBy: { id: "asc" },
    take: 50,
    ...(after ? { cursor: { id: after }, skip: 1 } : {}),
  });
}
