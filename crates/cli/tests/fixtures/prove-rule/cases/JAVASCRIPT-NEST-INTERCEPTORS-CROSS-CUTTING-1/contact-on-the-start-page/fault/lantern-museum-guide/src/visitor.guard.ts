import { createHash } from "node:crypto";

import {
  type CanActivate,
  createParamDecorator,
  type ExecutionContext,
  Injectable,
  UnauthorizedException,
} from "@nestjs/common";
import type { Request } from "express";
import { Pool } from "pg";

export interface Visitor {
  id: string;
  language: "en" | "de" | "fr";
}

/** The visitor of a request that has passed the guard. */
export function visitorOf(context: ExecutionContext): Visitor {
  const { visitor } = context.switchToHttp().getRequest<Request & { visitor?: Visitor }>();
  if (!visitor) {
    throw new UnauthorizedException();
  }
  return visitor;
}

export const SignedIn = createParamDecorator((_data: unknown, context: ExecutionContext) =>
  visitorOf(context),
);

/** Lets a request of the guide app pass when somebody is signed in to it. */
@Injectable()
export class VisitorGuard implements CanActivate {
  constructor(private readonly pool: Pool) {}

  async canActivate(context: ExecutionContext): Promise<boolean> {
    const request = context.switchToHttp().getRequest<Request & { visitor?: Visitor }>();
    const [scheme, token] = (request.get("authorization") ?? "").split(" ");
    if (scheme !== "Bearer" || !token) {
      throw new UnauthorizedException();
    }
    const found = await this.pool.query<Visitor>(
      `SELECT visitors.id, visitors.language
         FROM app_sessions JOIN visitors ON visitors.id = app_sessions.visitor_id
        WHERE app_sessions.token_hash = $1 AND app_sessions.expires_at > now()`,
      [createHash("sha256").update(token).digest("hex")],
    );
    if (!found.rows[0]) {
      throw new UnauthorizedException();
    }
    request.visitor = found.rows[0];
    return true;
  }
}
