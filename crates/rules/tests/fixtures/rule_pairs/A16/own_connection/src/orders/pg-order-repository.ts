import type { Pool } from "pg";
import type { Order, OrderRepository } from "./order-repository";

export class PgOrderRepository implements OrderRepository {
  constructor(private readonly pool: Pool) {}

  async findForCustomer(customerId: string): Promise<Order[]> {
    const { rows } = await this.pool.query(
      'select id, placed_at as "placedAt" from orders where customer_id = $1 order by placed_at desc limit 50',
      [customerId],
    );
    return rows;
  }
}
