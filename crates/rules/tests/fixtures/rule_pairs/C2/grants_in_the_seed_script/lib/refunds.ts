import { can } from "./permissions";
import type { User } from "./user";

export async function mayRefund(user: User) {
  return can(user, "refunds.create");
}
