import { Pool } from "pg";
import { PostgresOrderRepository } from "../repositories/orders";

export class OrderService {
  private readonly orders = new PostgresOrderRepository(
    new Pool({ connectionString: process.env.DATABASE_URL }),
  );

  total(id: string): Promise<number> {
    return this.orders.total(id);
  }
}
