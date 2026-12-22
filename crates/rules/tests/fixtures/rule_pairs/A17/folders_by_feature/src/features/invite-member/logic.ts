import { addInvitedMember, memberWithEmail } from "./data";

export async function inviteMember(teamId: string, email: string) {
  if (await memberWithEmail(teamId, email)) return { invited: false as const };
  const member = await addInvitedMember(teamId, email);
  return { invited: true as const, memberId: member.id };
}
