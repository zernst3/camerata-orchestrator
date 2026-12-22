// src/pages/OrderPage.tsx
export function OrderPage({ id }: { id: string }) {
  const { data: order } = useQuery({ queryKey: ["order", id], queryFn: () => getOrder(id) });
  if (!order) return <Spinner />;
  return <CustomerCard customerId={order.customerId} />;
}

// src/components/CustomerCard.tsx
export function CustomerCard({ customerId }: { customerId: string }) {
  const { data } = useQuery({
    queryKey: ["customer", customerId],
    queryFn: () => getCustomer(customerId),
  });
  return <p>{data?.name}</p>;
}
