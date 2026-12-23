// lib/schema.ts
export const customers = pgTable("customers", {
  id: uuid("id").primaryKey(),
  firstName: text("first_name").notNull(),
  dateOfBirth: date("date_of_birth"),
  iban: text("iban"),
  notes: text("notes"),
  plan: text("plan").notNull(),
  renewsOn: date("renews_on").notNull(),
});

// lib/reminder.ts
export async function writeReminder(id: string) {
  const [customer] = await db
    .select({ firstName: customers.firstName, plan: customers.plan, renewsOn: customers.renewsOn })
    .from(customers)
    .where(eq(customers.id, id));
  const { text } = await generateText({
    model,
    maxOutputTokens: 300,
    prompt: `Write a friendly reminder that the plan renews soon. Customer: ${JSON.stringify(customer)}`,
  });
  return text;
}
