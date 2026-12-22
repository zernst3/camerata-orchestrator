import express from "express";
import { pool } from "./pool";

export const pages = express.Router();

pages.get("/pages/:slug", async (req, res) => {
  const { rows } = await pool.query("select slug, title from pages where slug = $1", [req.params.slug]);
  if (rows.length === 0) {
    res.status(404).json({ error: { code: "NOT_FOUND" } });
    return;
  }
  res.json(rows[0]);
});
