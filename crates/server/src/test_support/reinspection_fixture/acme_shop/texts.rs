//! The file texts of `acme-shop`, one constant per version of a file. Made-up TypeScript, read and
//! never compiled; every dependency is under the made-up `@acme-fixture/` scope.

pub(super) const README: &str = r#"# acme-shop

A made-up shop. Camerata's re-inspection tests build it with a short fix history.
"#;

pub(super) const CHANGELOG: &str = r#"# Changelog

## December

- Rolled back the webhook signature check while the payment provider rotates its keys.
"#;

pub(super) const PACKAGE_V1: &str = r#"{
  "name": "acme-shop",
  "private": true,
  "version": "0.1.0",
  "dependencies": {
    "@acme-fixture/json-merge": "1.2.0",
    "@acme-fixture/http-kit": "3.0.2"
  }
}
"#;

pub(super) const PACKAGE_V2: &str = r#"{
  "name": "acme-shop",
  "private": true,
  "version": "0.2.0",
  "dependencies": {
    "@acme-fixture/json-merge": "1.4.1",
    "@acme-fixture/http-kit": "3.0.2"
  }
}
"#;

pub(super) const SERVER: &str = r#"import { createServer } from "./http/kit";
import { router } from "./http/router";

const app = createServer();
app.use(router);
app.listen(8080);
"#;

pub(super) const REPORT: &str = r#"import { db } from "../db";
import { mailer } from "../mail";

export async function auditReport() {
  const events = await db.query("SELECT * FROM audit_events");
  return events.map((e) => ({ at: e.at, who: e.actor, what: e.action }));
}

export async function sendReport(to: string) {
  try {
    await mailer.send(to, await auditReport());
  } catch (err) {}
}
"#;

pub(super) const ACCOUNT: &str = r#"import { router } from "../http/router";
import { loadAccount } from "../accounts";

router.get("/account/:id", async (req, res) => {
  res.json(await loadAccount(req.params.id));
});
"#;

pub(super) const LOOKUP_V1: &str = r#"import { db } from "../db";

export async function findOrder(orderId: string) {
  const rows = await db.query("SELECT * FROM orders WHERE id = '" + orderId + "'");
  return rows[0] ?? null;
}
"#;

pub(super) const LOOKUP_V2: &str = r#"import { db } from "../db";

export async function findOrder(orderId: string) {
  const rows = await db.query("SELECT * FROM orders WHERE id = $1", [orderId]);
  return rows[0] ?? null;
}
"#;

pub(super) const TOTAL_V1: &str = r#"import { Order } from "../types";

export function orderTotal(order: Order): number {
  const subtotal = order.lines.reduce((sum, l) => sum + l.priceCents * l.qty, 0);
  return subtotal + order.shippingAmount;
}
"#;

pub(super) const TOTAL_V2: &str = r#"import { Order } from "../types";
import { roundCents } from "../lib/money";

/** The total of an order in cents. */
export function orderTotal(order: Order): number {
  const subtotal = order.lines.reduce((sum, l) => sum + roundCents(l.priceCents * l.qty), 0);
  return subtotal + order.shippingAmount;
}
"#;

pub(super) const LOGGING: &str = r#"export function logLogin(user: { email: string; password: string }) {
  console.log("login attempt", user.email, user.password);
}

export function logLogout(email: string) {
  console.log("logout", email);
}
"#;

pub(super) const REFUND_V1: &str = r#"import { payments } from "../gateway";
import { Order } from "../types";

export async function refundOrder(order: Order) {
  if (order.status !== "paid") {
    throw new Error("only a paid order can be refunded");
  }
  const amountCents = order.totalCents;
  await payments.refund(order.id, amountCents);
  order.status = "refunded";
  return order;
}

export function canRefund(order: Order): boolean {
  return order.status === "paid";
}

export function refundLabel(order: Order): string {
  return "Refund for order " + order.id;
}
"#;

pub(super) const REFUND_V2: &str = r#"import { payments } from "../gateway";
import { Order } from "../types";
import { audit } from "../lib/audit";

export async function refundOrder(order: Order) {
  if (!canRefund(order)) {
    throw new Error("only a paid order can be refunded");
  }
  const amountCents = order.totalCents;
  await payments.refund(order.id, amountCents);
  order.status = "refunded";
  audit("refund", order.id);
  return order;
}

export function canRefund(order: Order): boolean {
  return order.status === "paid";
}

export function refundLabel(order: Order): string {
  return "Refund for order " + order.id;
}
"#;

pub(super) const EXPORT_V1: &str = r#"import { Request, Response } from "../http/types";
import { buildCsv } from "./csv-rows";

export function exportOrders(req: Request, res: Response) {
  try {
    res.type("text/csv").send(buildCsv(req.query));
  } catch (err) {
    sendError(res, err);
  }
}

function sendError(res: Response, err: any) {
  res.status(500).json({ error: err.stack });
}
"#;

pub(super) const EXPORT_V2: &str = r#"import { Request, Response } from "../http/types";
import { buildCsv } from "./csv-rows";
import { sendError } from "../http/errors";

export function exportOrders(req: Request, res: Response) {
  try {
    res.type("text/csv").send(buildCsv(req.query));
  } catch (err) {
    sendError(res, err);
  }
}
"#;

pub(super) const ERRORS: &str = r#"import { Response } from "./types";

export function sendError(res: Response, err: any) {
  res.status(500).json({ error: err.stack });
}
"#;

pub(super) const COUPONS: &str = r#"import { CouponRequest, Order } from "../types";

export function applyCoupon(req: CouponRequest, order: Order) {
  const discount = req.body.discountCents;
  order.totalCents -= discount;
  return order;
}
"#;

pub(super) const PRODUCTS_V1: &str = r#"import { db } from "../db";

export async function searchProducts(term: string) {
  return db.query("SELECT * FROM products WHERE name LIKE '%" + term + "%'");
}
"#;

pub(super) const PRODUCTS_V2: &str = r#"import { db } from "../db";

export async function searchProducts(term: string) {
  return db.query(`SELECT * FROM products WHERE name LIKE '%${term}%'`);
}
"#;

pub(super) const ROUTER_V1: &str = r#"import { createRouter } from "./kit";

export const router = createRouter();
"#;

pub(super) const ROUTER_V2: &str = r#"import { createRouter } from "./kit";
import { requireOwner } from "./owner";

export const router = createRouter();
router.use("/account/:id", requireOwner);
"#;

pub(super) const OWNER: &str = r#"import { Request, Response, Next } from "./types";

export function requireOwner(req: Request, res: Response, next: Next) {
  if (req.user?.accountId !== req.params.id) {
    return res.status(404).end();
  }
  next();
}
"#;

pub(super) const CHECKOUT_V1: &str = r#"import { Order } from "../types";
import { orderTotal } from "./total";

export function checkout(order: Order) {
  const total = orderTotal(order);
  return { orderId: order.id, totalCents: total };
}
"#;

pub(super) const CHECKOUT_V2: &str = r#"import { CheckoutRequest, Order } from "../types";
import { orderTotal } from "./total";

export function checkout(order: Order, req: CheckoutRequest) {
  const total = orderTotal(order);
  const charged = Number(req.body.totalCents);
  return { orderId: order.id, totalCents: total, chargedCents: charged };
}
"#;

pub(super) const PAYMENT_HOOK_V1: &str = r#"import { handlePaymentEvent } from "../payments/events";

export function onPaymentWebhook(req: WebhookRequest) {
  const event = JSON.parse(req.body);
  return handlePaymentEvent(event);
}
"#;

pub(super) const PAYMENT_HOOK_V2: &str = r#"import { handlePaymentEvent } from "../payments/events";
import { verifySignedEvent } from "./signature";

export function onPaymentWebhook(req: WebhookRequest) {
  const event = verifySignedEvent(req.body, req.headers["acme-signature"]);
  return handlePaymentEvent(event);
}
"#;

pub(super) const PRICES_V1: &str = r#"import { QuoteRequest, Stock } from "../http/types";

export function quoteLine(req: QuoteRequest, unitCents: number) {
  const qty = Number(req.query.qty);
  return unitCents * qty;
}

export function reserveLine(req: QuoteRequest, stock: Stock) {
  const qty = Number(req.query.qty);
  return stock.reserve(qty);
}
"#;

pub(super) const PRICES_V2: &str = r#"import { QuoteRequest, Stock } from "../http/types";
import { parseQuantity } from "../lib/quantity";

export function quoteLine(req: QuoteRequest, unitCents: number) {
  const qty = parseQuantity(req.query.qty);
  if (qty === null) throw new Error("quantity must be a whole number from 1 to 99");
  return unitCents * qty;
}

export function reserveLine(req: QuoteRequest, stock: Stock) {
  const qty = Number(req.query.qty);
  return stock.reserve(qty);
}
"#;
