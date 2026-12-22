import type { PrismaClient } from "@prisma/client";

export class OrderRepository {
  constructor(private readonly prisma: PrismaClient) {}

  findForCustomer(customerId: string) {
    return this.prisma.order.findMany({ where: { customerId }, take: 50 });
  }
}
