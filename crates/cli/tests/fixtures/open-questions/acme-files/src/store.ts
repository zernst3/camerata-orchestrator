import { createHash } from "node:crypto";
import pg from "pg";

export class Store {
  private readonly pool: pg.Pool;

  constructor(url: string) {
    this.pool = new pg.Pool({ connectionString: url });
  }

  files = {
    replace: async (id: string, next: string) => {
      const found = await this.pool.query(
        "with old as (select path from files where id = $1 for update) " +
          "update files set path = $2 where id = $1 returning (select path from old) as old_path",
        [id, next],
      );
      return { oldPath: found.rows[0].old_path as string };
    },
  };

  tokens = {
    create: async (email: string, token: string) => {
      const hash = createHash("sha256").update(token).digest("hex");
      await this.pool.query("insert into tokens (email, hash) values ($1, $2)", [email, hash]);
      return token;
    },
  };
}
