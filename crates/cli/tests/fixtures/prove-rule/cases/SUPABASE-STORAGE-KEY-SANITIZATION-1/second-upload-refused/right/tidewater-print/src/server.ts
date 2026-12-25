import { randomUUID } from "node:crypto";

import { createClient } from "@supabase/supabase-js";
import express, { type NextFunction, type Request, type Response } from "express";
import { rateLimit } from "express-rate-limit";
import helmet from "helmet";
import multer from "multer";
import { z } from "zod";

const settings = z
  .object({
    SUPABASE_URL: z.url(),
    SUPABASE_SECRET_KEY: z.string().min(1),
    PORT: z.coerce.number().int().default(8080),
  })
  .parse(process.env);

/** Customers have no rights of their own on orders or files: this server decides for them. */
const supabase = createClient(settings.SUPABASE_URL, settings.SUPABASE_SECRET_KEY, {
  auth: { persistSession: false, autoRefreshToken: false },
});

const ARTWORK_TYPES: Record<string, string> = {
  "application/pdf": "pdf",
  "image/png": "png",
  "image/tiff": "tiff",
};

const artworkUpload = multer({
  storage: multer.memoryStorage(),
  limits: { fileSize: 40 * 1024 * 1024, files: 1 },
  fileFilter: (_req, file, done) => done(null, file.mimetype in ARTWORK_TYPES),
}).single("artwork");

const logoUpload = multer({
  storage: multer.memoryStorage(),
  limits: { fileSize: 2 * 1024 * 1024, files: 1 },
  fileFilter: (_req, file, done) => done(null, file.mimetype === "image/png"),
}).single("logo");

const uploadLimit = rateLimit({ windowMs: 60 * 60 * 1000, limit: 40 });

const orderId = z.uuid();

const newOrder = z.object({
  product: z.enum(["poster", "flyer", "business-card", "banner"]),
  copies: z.number().int().min(1).max(20_000),
  notes: z.string().max(1_000).default(""),
});

const app = express();
app.set("trust proxy", 1);
app.use(helmet());
app.use(express.json({ limit: "20kb" }));

/** Every address below needs a customer who is signed in. */
async function customerOnly(req: Request, res: Response, next: NextFunction) {
  const token = req.get("authorization")?.replace(/^Bearer /, "");
  const { data } = token ? await supabase.auth.getUser(token) : { data: { user: null } };
  if (!data.user) {
    res.status(401).json({ problem: "signed-out" });
    return;
  }
  res.locals.customer = data.user.id;
  next();
}

async function ownOrder(id: unknown, customer: string) {
  const parsed = orderId.safeParse(id);
  if (!parsed.success) return null;
  const { data, error } = await supabase
    .from("orders")
    .select("id, status, product, copies")
    .eq("id", parsed.data)
    .eq("customer_id", customer)
    .maybeSingle();
  if (error) throw error;
  return data;
}

app.get("/healthz", (_req, res) => {
  res.json({ status: "ok" });
});

app.use(customerOnly);

app.post("/orders", async (req, res) => {
  const form = newOrder.safeParse(req.body);
  if (!form.success) {
    res.status(400).json({ problem: "form" });
    return;
  }
  const { data, error } = await supabase
    .from("orders")
    .insert({ ...form.data, customer_id: res.locals.customer, status: "draft" })
    .select("id")
    .single();
  if (error) throw error;
  res.status(201).json({ id: data.id });
});

app.get("/orders/:id", async (req, res) => {
  const order = await ownOrder(req.params.id, res.locals.customer);
  if (!order) {
    res.status(404).json({ problem: "order" });
    return;
  }
  const { data, error } = await supabase
    .from("order_files")
    .select("id, original_name, bytes, uploaded_at")
    .eq("order_id", order.id)
    .order("uploaded_at");
  if (error) throw error;
  res.json({ ...order, files: data });
});

app.post("/orders/:id/artwork", uploadLimit, artworkUpload, async (req, res) => {
  const customer: string = res.locals.customer;
  const order = await ownOrder(req.params.id, customer);
  if (!order || order.status !== "draft") {
    res.status(404).json({ problem: "order" });
    return;
  }
  const file = req.file;
  if (!file) {
    res.status(400).json({ problem: "file" });
    return;
  }
  const path = `${customer}/${randomUUID()}.${ARTWORK_TYPES[file.mimetype]}`;
  const stored = await supabase.storage
    .from("artwork")
    .upload(path, file.buffer, { contentType: file.mimetype, upsert: false });
  if (stored.error) throw stored.error;
  const { data, error } = await supabase
    .from("order_files")
    .insert({
      order_id: order.id,
      path,
      original_name: file.originalname.slice(0, 200),
      bytes: file.size,
    })
    .select("id")
    .single();
  if (error) throw error;
  res.status(201).json({ id: data.id });
});

app.get("/orders/:id/artwork/:file", async (req, res) => {
  const order = await ownOrder(req.params.id, res.locals.customer);
  const wanted = orderId.safeParse(req.params.file);
  if (!order || !wanted.success) {
    res.status(404).json({ problem: "file" });
    return;
  }
  const { data: file, error } = await supabase
    .from("order_files")
    .select("path, original_name")
    .eq("id", wanted.data)
    .eq("order_id", order.id)
    .maybeSingle();
  if (error) throw error;
  if (!file) {
    res.status(404).json({ problem: "file" });
    return;
  }
  const link = await supabase.storage
    .from("artwork")
    .createSignedUrl(file.path, 5 * 60, { download: file.original_name });
  if (link.error) throw link.error;
  res.json({ url: link.data.signedUrl });
});

app.post("/orders/:id/submit", async (req, res) => {
  const order = await ownOrder(req.params.id, res.locals.customer);
  if (!order) {
    res.status(404).json({ problem: "order" });
    return;
  }
  const { count, error: countError } = await supabase
    .from("order_files")
    .select("id", { count: "exact", head: true })
    .eq("order_id", order.id);
  if (countError) throw countError;
  if (!count) {
    res.status(409).json({ problem: "no-artwork" });
    return;
  }
  const { data, error } = await supabase
    .from("orders")
    .update({ status: "submitted", submitted_at: new Date().toISOString() })
    .eq("id", order.id)
    .eq("status", "draft")
    .select("id");
  if (error) throw error;
  res.status(data.length ? 200 : 409).json({ submitted: data.length === 1 });
});

/** The logo that is printed on a customer's delivery notes. There is one, the newest. */
app.put("/me/logo", uploadLimit, logoUpload, async (req, res) => {
  const file = req.file;
  if (!file) {
    res.status(400).json({ problem: "file" });
    return;
  }
  const { error } = await supabase.storage
    .from("logos")
    .upload(`${res.locals.customer}/logo.png`, file.buffer, {
      contentType: "image/png",
      upsert: true,
    });
  if (error) throw error;
  res.json({ status: "saved" });
});

app.use((error: unknown, req: Request, res: Response, _next: NextFunction) => {
  if (error instanceof multer.MulterError) {
    res.status(400).json({ problem: "file" });
    return;
  }
  const kind = error instanceof Error ? error.name : "unknown";
  console.error("print request failed", req.method, req.path, kind);
  res.status(500).json({ problem: "server" });
});

const server = app.listen(settings.PORT);

process.on("SIGTERM", () => {
  server.close();
});
