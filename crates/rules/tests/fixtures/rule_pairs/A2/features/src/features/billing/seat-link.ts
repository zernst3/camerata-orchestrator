import { newToken } from "../invites/internal/token";

export function seatLink(planId: string) {
  return `/seats/${planId}/${newToken()}`;
}
