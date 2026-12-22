import { can } from "./permissions";
import type { User } from "./user";

export async function mayRefund(user: User) {
  return user.role === "support" || (await can(user, "refunds.create"));
}
