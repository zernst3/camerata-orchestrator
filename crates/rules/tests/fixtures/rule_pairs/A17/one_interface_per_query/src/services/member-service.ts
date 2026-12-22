import type { CountMembersRepository } from "../domain/count-members-repository";
import type { FindMemberByEmailRepository } from "../domain/find-member-by-email-repository";
import type { ListActiveMembersRepository } from "../domain/list-active-members-repository";

export class MemberService {
  constructor(
    private readonly byEmail: FindMemberByEmailRepository,
    private readonly active: ListActiveMembersRepository,
    private readonly counter: CountMembersRepository,
  ) {}

  async overview(teamId: string) {
    return { count: await this.counter.count(teamId), members: await this.active.list(teamId, 50) };
  }

  isMember(teamId: string, email: string) {
    return this.byEmail.find(teamId, email).then((member) => member !== null);
  }
}
