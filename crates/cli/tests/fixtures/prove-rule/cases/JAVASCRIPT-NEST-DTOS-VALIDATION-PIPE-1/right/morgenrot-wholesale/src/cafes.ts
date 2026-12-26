import { createHash } from "node:crypto";

import {
  type CanActivate,
  createParamDecorator,
  type ExecutionContext,
  Injectable,
  UnauthorizedException,
} from "@nestjs/common";
import { InjectRepository } from "@nestjs/typeorm";
import type { Request } from "express";
import { Column, Entity, PrimaryGeneratedColumn, Repository } from "typeorm";

/** A café that buys from the bakery. Its till sends the key with every request. */
@Entity("cafes")
export class Cafe {
  @PrimaryGeneratedColumn("uuid")
  id: string;

  @Column("text")
  name: string;

  @Column("text", { name: "key_hash", unique: true, select: false })
  keyHash: string;

  @Column("boolean", { default: true })
  active: boolean;
}

type CafeRequest = Request & { cafe?: Cafe };

@Injectable()
export class CafeGuard implements CanActivate {
  constructor(@InjectRepository(Cafe) private readonly cafes: Repository<Cafe>) {}

  async canActivate(context: ExecutionContext): Promise<boolean> {
    const request = context.switchToHttp().getRequest<CafeRequest>();
    const key = request.get("x-cafe-key");
    if (!key) {
      throw new UnauthorizedException();
    }
    const keyHash = createHash("sha256").update(key).digest("hex");
    const cafe = await this.cafes.findOneBy({ keyHash, active: true });
    if (!cafe) {
      throw new UnauthorizedException();
    }
    request.cafe = cafe;
    return true;
  }
}

/** The café that sent the request, as the guard found it. */
export const CurrentCafe = createParamDecorator(
  (_data: unknown, context: ExecutionContext) =>
    context.switchToHttp().getRequest<CafeRequest>().cafe,
);
