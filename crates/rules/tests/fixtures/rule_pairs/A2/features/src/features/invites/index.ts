import { newToken } from "./internal/token";

export function inviteLink(teamId: string) {
  return `/join/${teamId}/${newToken()}`;
}
