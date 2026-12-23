// lib/tools.ts
export const orderTools = {
  getOrder: tool({
    description: "Get an order. Only use it for the current customer.",
    inputSchema: z.object({ customerId: z.string().uuid(), orderId: z.string().uuid() }),
    execute: async ({ customerId, orderId }) => {
      const { data, error } = await supabaseAdmin
        .from("orders")
        .select("id, status, placed_at")
        .eq("id", orderId)
        .eq("customer_id", customerId)
        .maybeSingle();
      if (error) throw error;
      return data;
    },
  }),
};
