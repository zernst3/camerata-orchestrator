import { Pool } from "pg";

export class OrderService {
  private readonly db = new Pool({ connectionString: process.env.DATABASE_URL });

  async latest(customerId: string) {
    const { rows } = await this.db.query(
      "select id, placed_at from orders where customer_id = $1 order by placed_at desc limit 50",
      [customerId],
    );
    return rows;
  }
}
