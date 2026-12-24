// web.Dockerfile
export const command = ["node", "dist/server.js"];

// src/server.ts
app.post("/checkout", requireUser, chargeThenSaveOrder);
const server = app.listen(8080);
process.on("SIGTERM", () => {
  server.close(() => process.exit(0));
  setTimeout(() => process.exit(1), 20_000).unref();
});
