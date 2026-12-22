import express from "express";
import { reportsFor } from "./reports";

export const pages = express.Router();

pages.get("/reports/:year", async (req, res) => {
  res.json(await reportsFor(req.params.year));
});
