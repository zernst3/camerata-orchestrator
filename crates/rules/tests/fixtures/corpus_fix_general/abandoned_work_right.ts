// src/routes/notifications.ts
app.get("/notifications/stream", requireUser, async (req, res) => {
  res.writeHead(200, { "Content-Type": "text/event-stream" });
  let open = true;
  req.on("close", () => {
    open = false;
  });
  let last = new Date();
  while (open) {
    const rows = await db.notification.findMany({
      where: { userId: req.user.id, createdAt: { gt: last } },
      take: 20,
    });
    if (rows.length) last = rows[rows.length - 1].createdAt;
    for (const row of rows) res.write(`data: ${JSON.stringify(row)}\n\n`);
    await sleep(2000);
  }
});
