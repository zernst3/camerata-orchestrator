// lib/tools.ts
export const orderTools = (session: Session) => ({
  getOrder: tool({
    description: "Get an order of the customer.",
    inputSchema: z.object({ orderId: z.string().uuid() }),
    execute: async ({ orderId }) => {
      const { data, error } = await supabaseAdmin
        .from("orders")
        .select("id, status, placed_at")
        .eq("id", orderId)
        .eq("customer_id", session.customerId)
        .maybeSingle();
      if (error) throw error;
      return data;
    },
  }),
});
