// web.Dockerfile
export const command = ["node", "dist/server.js"];

// src/server.ts
app.post("/checkout", requireUser, chargeThenSaveOrder);
app.listen(8080);
process.on("SIGTERM", () => {
  logger.info("stopping");
  process.exit(0);
});
