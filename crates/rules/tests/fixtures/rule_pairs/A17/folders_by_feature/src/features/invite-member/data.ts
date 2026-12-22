import { db } from "../../lib/db";

export function memberWithEmail(teamId: string, email: string) {
  return db.member.findFirst({ where: { teamId, email }, select: { id: true } });
}

export function addInvitedMember(teamId: string, email: string) {
  return db.member.create({ data: { teamId, email, state: "invited" }, select: { id: true } });
}
