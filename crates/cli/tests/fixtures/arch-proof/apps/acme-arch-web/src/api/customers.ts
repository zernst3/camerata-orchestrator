import { apiFetch } from "./client";
import type { Customer } from "../types";

export async function listCustomers(term: string, signal?: AbortSignal) {
  const data = await apiFetch<{ customers: Customer[] }>(
    `/api/customers?q=${encodeURIComponent(term)}`,
    { signal },
  );
  return data.customers;
}

export async function getCustomer(id: string) {
  const data = await apiFetch<{ customer: Customer }>(`/api/customers/${id}`);
  return data.customer;
}

export async function storeCustomerProfile(id: string, profile: Omit<Customer, "id">) {
  // Edits go through the same verb the server takes for profile changes.
  const data = await apiFetch<{ customer: Customer }>(`/api/customers/${id}`, {
    method: "PATCH",
    body: profile,
  });
  return data.customer;
}
