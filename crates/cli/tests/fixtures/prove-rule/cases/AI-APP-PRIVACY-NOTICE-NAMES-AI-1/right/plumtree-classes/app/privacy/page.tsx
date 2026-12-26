import type { Metadata } from "next";

export const metadata: Metadata = { title: "Privacy at Plumtree Evening Classes" };

const RECIPIENTS = [
  {
    name: "Stripe",
    gets: "your name, your email address and what you pay for",
    why: "to take the fee for a class",
  },
  {
    name: "Postmark",
    gets: "your name, your email address and the text of our emails",
    why: "to send you confirmations and news about your class",
  },
  {
    name: "Anthropic",
    gets: "your name and the messages you write to your teacher",
    why: "to sum up the week's messages for your teacher before class, with its AI model Claude",
  },
  {
    name: "Hetzner",
    gets: "everything that is stored in your account",
    why: "to run the servers of this site in Falkenstein, Germany",
  },
];

export default function PrivacyPage() {
  return (
    <main>
      <h1>Privacy</h1>
      <p>Last changed on 2 November 2026.</p>

      <h2>Who we are</h2>
      <p>
        Plumtree Evening Classes Ltd, 14 Orchard Row, Ludlow. Write to privacy@plumtree.example
        with any question about your data.
      </p>

      <h2>What we keep</h2>
      <ul>
        <li>Your name and email address, from the day you sign up for a class.</li>
        <li>The classes you took and what you paid. Tax law asks us to keep this for six years.</li>
        <li>The messages you write to your teacher, until three months after the class ends.</li>
      </ul>

      <h2>Why we may</h2>
      <p>
        We need this to hold the class you booked. We don&apos;t sell your data, and we don&apos;t
        use it for advertising.
      </p>

      <h2>Who else gets it</h2>
      <p>Your teacher sees your name and your messages. These companies work for us:</p>
      <ul>
        {RECIPIENTS.map((each) => (
          <li key={each.name}>
            <strong>{each.name}</strong> gets {each.gets}, {each.why}.
          </li>
        ))}
      </ul>
      <p>Nobody else gets your data unless a law makes us hand it over.</p>

      <h2>What you can ask for</h2>
      <p>
        You can ask for a copy of your data, have it corrected or have it deleted. We answer within
        a month. If you aren&apos;t happy with the answer, you can complain to the Information
        Commissioner&apos;s Office.
      </p>
    </main>
  );
}
