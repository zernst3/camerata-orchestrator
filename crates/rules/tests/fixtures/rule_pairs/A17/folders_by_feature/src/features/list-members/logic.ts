import { membersOfTeam } from "./data";

export async function listMembers(teamId: string, after?: string) {
  const members = await membersOfTeam(teamId, after);
  return { members, next: members.length === 50 ? members[49].id : null };
}
