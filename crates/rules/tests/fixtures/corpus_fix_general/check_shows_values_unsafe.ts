// cart.test.ts
it("adds the shipping", () => {
  const cart = addShipping(cartOf(80));
  expect(cart.total === 90).toBe(true);
  expect(cart.lines.length > 1).toBe(true);
  expect(cart.labels.includes("Shipping")).toBe(true);
});

it("is free from 100 on", () => {
  expect(addShipping(cartOf(100)).total === 100).toBe(true);
  expect(addShipping(cartOf(120)).total === 120).toBe(true);
});
