// src/server.ts
export const context = new AsyncLocalStorage<{ userId: string }>();
export const pool = new Pool({ connectionString: process.env.DATABASE_URL });

app.use(requireUser);
app.use((req, _res, next) => context.run({ userId: req.user.id }, next));
app.get("/orders", async (_req, res) => {
  const { userId } = context.getStore()!;
  const { rows } = await pool.query("select * from orders where user_id = $1 limit 50", [userId]);
  res.json(rows);
});
