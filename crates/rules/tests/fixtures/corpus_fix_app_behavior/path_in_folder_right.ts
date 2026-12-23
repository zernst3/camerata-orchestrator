// src/routes/manuals.ts
const MANUALS = path.resolve("manuals");

router.get("/manuals/:name", requireSession, (req, res, next) => {
  res.sendFile(req.params.name, { root: MANUALS }, (err) => err && next(err));
});
