export interface CountMembersRepository {
  count(teamId: string): Promise<number>;
}
