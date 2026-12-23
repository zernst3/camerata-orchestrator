// web.Dockerfile
export const command = ["node", "dist/server.js"];

// src/server.ts
app.use(express.json());
const videos = multer({ dest: "/tmp/uploads", limits: { fileSize: 200 * 1024 * 1024 } });
app.post("/videos", requireUser, videos.single("video"), async (req, res) => {
  const id = await queueVideo(req.user.id, req.file.path);
  res.status(202).json({ id });
});
