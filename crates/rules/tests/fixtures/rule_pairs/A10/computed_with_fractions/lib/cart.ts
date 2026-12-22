type Line = { price: number; quantity: number };

export function cartTotal(lines: Line[]) {
  return lines.reduce((sum, line) => sum + line.price * line.quantity, 0);
}
