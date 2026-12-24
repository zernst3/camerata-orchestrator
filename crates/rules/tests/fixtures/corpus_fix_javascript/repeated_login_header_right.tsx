// lib/client-api.ts
import { getAccessToken } from "@/lib/auth-client";

export async function apiGet<T>(path: string): Promise<T> {
  const response = await fetch(path, {
    headers: { Authorization: `Bearer ${await getAccessToken()}` },
  });
  if (response.status === 401) window.location.assign("/sign-in");
  if (!response.ok) throw new Error(`${path}: ${response.status}`);
  return (await response.json()) as T;
}

// components/orders.tsx
"use client";

import useSWR from "swr";
import { apiGet } from "@/lib/client-api";

type Order = { id: string; number: string };

export function Orders() {
  const { data } = useSWR("/api/orders", apiGet<Order[]>);
  return <ul>{data?.map((item) => <li key={item.id}>{item.number}</li>)}</ul>;
}

// components/invoices.tsx
"use client";

import useSWR from "swr";
import { apiGet } from "@/lib/client-api";

type Invoice = { id: string; number: string };

export function Invoices() {
  const { data } = useSWR("/api/invoices", apiGet<Invoice[]>);
  return <ul>{data?.map((item) => <li key={item.id}>{item.number}</li>)}</ul>;
}

// components/customers.tsx
"use client";

import useSWR from "swr";
import { apiGet } from "@/lib/client-api";

type Customer = { id: string; name: string };

export function Customers() {
  const { data } = useSWR("/api/customers", apiGet<Customer[]>);
  return <ul>{data?.map((item) => <li key={item.id}>{item.name}</li>)}</ul>;
}
