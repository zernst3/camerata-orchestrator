// web.Dockerfile
export const command = ["node", "dist/server.js"];

// src/server.ts
app.use(express.json());
const files = multer({ storage: multer.memoryStorage() });
app.post("/contact/attachment", files.single("file"), async (req, res) => {
  const key = await storage.put(req.file.originalname, req.file.buffer);
  res.status(201).json({ key });
});
