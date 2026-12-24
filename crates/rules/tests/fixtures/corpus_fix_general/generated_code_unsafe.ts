// supabase/migrations/20260911_invoices.sql
export const migration = "alter table invoices add column due_date date;";

// src/database.types.ts
export type Database = {
  public: {
    Tables: { invoices: { Row: { id: string; total: number; label?: string } } };
  };
};
