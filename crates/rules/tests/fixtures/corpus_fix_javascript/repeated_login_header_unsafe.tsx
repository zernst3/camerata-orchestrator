// components/orders.tsx
"use client";

import useSWR from "swr";
import { getAccessToken } from "@/lib/auth-client";

type Order = { id: string; number: string };

export function Orders() {
  const { data } = useSWR("/api/orders", async (path: string) => {
    const response = await fetch(path, {
      headers: { Authorization: `Bearer ${await getAccessToken()}` },
    });
    if (response.status === 401) window.location.assign("/sign-in");
    if (!response.ok) throw new Error(`${path}: ${response.status}`);
    return (await response.json()) as Order[];
  });
  return <ul>{data?.map((item) => <li key={item.id}>{item.number}</li>)}</ul>;
}

// components/invoices.tsx
"use client";

import useSWR from "swr";
import { getAccessToken } from "@/lib/auth-client";

type Invoice = { id: string; number: string };

export function Invoices() {
  const { data } = useSWR("/api/invoices", async (path: string) => {
    const response = await fetch(path, {
      headers: { Authorization: `Bearer ${await getAccessToken()}` },
    });
    if (response.status === 401) window.location.assign("/sign-in");
    if (!response.ok) throw new Error(`${path}: ${response.status}`);
    return (await response.json()) as Invoice[];
  });
  return <ul>{data?.map((item) => <li key={item.id}>{item.number}</li>)}</ul>;
}

// components/customers.tsx
"use client";

import useSWR from "swr";
import { getAccessToken } from "@/lib/auth-client";

type Customer = { id: string; name: string };

export function Customers() {
  const { data } = useSWR("/api/customers", async (path: string) => {
    const response = await fetch(path, {
      headers: { Authorization: `Bearer ${await getAccessToken()}` },
    });
    if (response.status === 401) window.location.assign("/sign-in");
    if (!response.ok) throw new Error(`${path}: ${response.status}`);
    return (await response.json()) as Customer[];
  });
  return <ul>{data?.map((item) => <li key={item.id}>{item.name}</li>)}</ul>;
}
