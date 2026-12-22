import { prisma } from "../prisma";
import { OrderRepository } from "./order.repository";

export class OrderService {
  private readonly orders = new OrderRepository(prisma);

  latest(customerId: string) {
    return this.orders.findForCustomer(customerId);
  }
}
