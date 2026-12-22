// lib/invoices.ts
const invoicesOf = unstable_cache(
  (userId: string) => db.invoice.findMany({ where: { userId }, take: 50 }),
  ["invoices"],
  { revalidate: 60 },
);

export async function getMyInvoices() {
  const user = await requireUser();
  return invoicesOf(user.id);
}
