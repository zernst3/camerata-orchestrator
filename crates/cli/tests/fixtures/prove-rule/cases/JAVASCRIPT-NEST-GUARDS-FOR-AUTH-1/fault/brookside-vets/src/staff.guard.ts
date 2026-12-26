import { createHash } from "node:crypto";

import {
  type CanActivate,
  type ExecutionContext,
  Injectable,
  UnauthorizedException,
} from "@nestjs/common";
import type { Request } from "express";
import { Pool } from "pg";

/** Lets a request pass when it carries the session of somebody who works at the practice. */
@Injectable()
export class StaffGuard implements CanActivate {
  constructor(private readonly pool: Pool) {}

  async canActivate(context: ExecutionContext): Promise<boolean> {
    const request = context.switchToHttp().getRequest<Request & { staffId?: string }>();
    const [scheme, token] = (request.get("authorization") ?? "").split(" ");
    if (scheme !== "Bearer" || !token) {
      throw new UnauthorizedException();
    }
    const found = await this.pool.query<{ staff_id: string }>(
      `SELECT staff_id FROM staff_sessions
        WHERE token_hash = $1 AND expires_at > now() AND ended_at IS NULL`,
      [createHash("sha256").update(token).digest("hex")],
    );
    if (!found.rows[0]) {
      throw new UnauthorizedException();
    }
    request.staffId = found.rows[0].staff_id;
    return true;
  }
}
