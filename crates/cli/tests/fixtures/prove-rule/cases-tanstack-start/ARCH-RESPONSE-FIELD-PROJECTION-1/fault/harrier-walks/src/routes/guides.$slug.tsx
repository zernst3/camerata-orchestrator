import { createFileRoute } from "@tanstack/react-router";

import { guidePage } from "../server/guides.functions";

export const Route = createFileRoute("/guides/$slug")({
  loader: ({ params }) => guidePage({ data: { slug: params.slug } }),
  head: ({ loaderData }) => ({
    meta: [{ title: loaderData ? `${loaderData.guide.name} | Harrier Walks` : "Harrier Walks" }],
  }),
  errorComponent: () => <p role="alert">This page could not be loaded. Please try again.</p>,
  notFoundComponent: () => <p>We have no guide with this name.</p>,
  component: GuidePage,
});

const day = new Intl.DateTimeFormat("en-GB", { dateStyle: "full", timeZone: "Europe/London" });
const time = new Intl.DateTimeFormat("en-GB", { timeStyle: "short", timeZone: "Europe/London" });

function GuidePage() {
  const { guide, walks } = Route.useLoaderData();

  return (
    <main>
      <h1>{guide.name}</h1>
      <p>Leads walks in {guide.region}</p>
      <p>{guide.bio}</p>
      <h2>Next walks</h2>
      {walks.length === 0 ? (
        <p>No walks are planned. Have a look again next week.</p>
      ) : (
        <ul>
          {walks.map((walk) => (
            <li key={walk.id}>
              <strong>{walk.title}</strong>, {walk.kilometres} km
              <br />
              {day.format(walk.startsAt)} at {time.format(walk.startsAt)}
            </li>
          ))}
        </ul>
      )}
    </main>
  );
}
