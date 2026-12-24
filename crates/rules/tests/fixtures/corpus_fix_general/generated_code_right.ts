// supabase/migrations/20260911_invoices.sql
export const migration = "alter table invoices add column due_date date;";

// src/database.types.ts
export type Database = {
  public: {
    Tables: { invoices: { Row: { id: string; total: number; due_date: string | null } } };
  };
};

// src/invoice.ts
import type { Database } from "./database.types";

type Row = Database["public"]["Tables"]["invoices"]["Row"];
export type InvoiceWithLabel = Row & { label: string };
