# What the owner decided on December 25, 2026

Everything marked TAKE or TAKE CHANGED in `COMPARED.md` (parts 1 and 2) and `COMPARED-3.md` (part 3) is approved, and so are the answers below. Apply `COMPARED.md` first, then `COMPARED-3.md`.

1. SEC-SECRET-COMPARED-SAFELY-1 stays, always low. 2.29 and 2.30 count, and its pointer in ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1 too. So all six new rules go in.
2. A secret check that lets everybody in while the secret isn't set: medium when the code can't show whether it is set, as grave as no check when the files show that it isn't.
3. The wider holes behind a login stay as they are for now.
4. FIREBASE-RULES-AUTH-ONLY-1: the limit goes up to critical, for apps where every account can make itself an administrator.
5. Any text to any address behind an account that anyone can create: high.
6. An import with only the major version, such as `npm:package@2`, is correct.
7. Raw error text to a visitor: medium, high only when the code itself sends a secret, the settings or another customer's data.
8. A login server that doesn't check the path of the return address: medium.
9. A page with private data that only `proxy.ts` protects: medium (3.06, end of the sentence by hand: "report that as medium").
10. A missing second factor for administrators: always high, never critical.
11. Private data in a Firebase database that anybody can read without a login: critical. The same for private stored files that are open to everybody.
12. ARCH-OBSERVABILITY-SILENT-FAILURE-1: the limit goes up to medium, with the sentence "It is medium when a save, a payment or a deletion fails that way, and low otherwise."
13. Running own commands or code on the server: critical, also when it takes an account that anyone can create.
14. The rule on state in the browser: the limit goes up to medium, for an old value that ends up in an order.
15. The eight style rules F1, F2, F3, F6, F7, F9, F10 and G6 never report a fault. **They stay on by default**, against the proposal in `COMPARED-3.md`, and only note which way the app does it.
