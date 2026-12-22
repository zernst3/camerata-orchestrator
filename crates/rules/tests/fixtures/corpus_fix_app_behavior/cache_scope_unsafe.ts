// lib/invoices.ts
export async function getMyInvoices() {
  const user = await requireUser();
  const invoices = unstable_cache(
    () => db.invoice.findMany({ where: { userId: user.id }, take: 50 }),
    ["invoices"],
    { revalidate: 60 },
  );
  return invoices();
}
