// src/routes/manuals.ts
const MANUALS = path.resolve("manuals");

router.get("/manuals", requireSession, async (req, res) => {
  const name = z.string().max(200).parse(req.query.name);
  const file = await readFile(path.join(MANUALS, name));
  res.type("application/pdf").send(file);
});
