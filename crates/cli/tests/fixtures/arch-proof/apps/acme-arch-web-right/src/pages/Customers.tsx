import { useState } from "react";
import { Link } from "react-router-dom";
import { useCustomerSearch } from "../hooks/useCustomerSearch";

export function Customers() {
  const [term, setTerm] = useState("");
  const { results, searching, error } = useCustomerSearch(term);
  return (
    <section>
      <h1>Customers</h1>
      <input
        type="search"
        placeholder="Search by name or email"
        value={term}
        onChange={(e) => setTerm(e.target.value)}
      />
      {searching && <p>Searching</p>}
      {error && <p className="error">{error}</p>}
      <ul>
        {results.map((customer) => (
          <li key={customer.id}>
            <Link to={`/customers/${customer.id}`}>{customer.name}</Link> {customer.email}
          </li>
        ))}
      </ul>
    </section>
  );
}
