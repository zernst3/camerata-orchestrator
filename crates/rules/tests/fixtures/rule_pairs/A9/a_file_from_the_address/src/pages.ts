import express from "express";
import { readFile } from "node:fs/promises";
import path from "node:path";

export const pages = express.Router();

pages.get("/pages/:name", async (req, res) => {
  const text = await readFile(path.join("pages", req.params.name), "utf8");
  res.type("text/plain").send(text);
});
