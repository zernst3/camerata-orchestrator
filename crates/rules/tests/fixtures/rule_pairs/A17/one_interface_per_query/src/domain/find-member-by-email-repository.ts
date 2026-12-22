import type { Member } from "./member";

export interface FindMemberByEmailRepository {
  find(teamId: string, email: string): Promise<Member | null>;
}
