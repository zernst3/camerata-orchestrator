// user.test.ts
it("locks the account after five wrong passwords", () => {
  const user = failLogin(activeUser(), 5);
  expect(user.locked).toBe(true);
  expect(isValidEmail(user.email)).toBe(true);
  expect(user.events.some((e) => e.type === "locked" && e.count === 5)).toBe(true);
  expect(user.wrongPasswords).toBe(5);
});
