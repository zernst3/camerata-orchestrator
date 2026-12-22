import type { Member } from "./member";

export interface ListActiveMembersRepository {
  list(teamId: string, limit: number): Promise<Member[]>;
}
