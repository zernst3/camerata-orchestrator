import { Pool } from "pg";
import { PgOrderRepository } from "./pg-order-repository";

export class OrderService {
  private orders = new PgOrderRepository(new Pool({ connectionString: process.env.DATABASE_URL }));

  latest(customerId: string) {
    return this.orders.findForCustomer(customerId);
  }
}
