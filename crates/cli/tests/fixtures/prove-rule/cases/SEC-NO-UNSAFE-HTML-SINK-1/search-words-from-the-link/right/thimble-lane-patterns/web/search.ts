/**
 * The search page of the Thimble Lane pattern library. Members borrow sewing patterns here.
 *
 * The words stand in the address as ?q=, so members can send each other a search, and the shelf
 * stands behind the #. The login is a cookie that the server sets.
 */

type Pattern = {
  id: string;
  title: string;
  maker: string;
  sizes: string;
  /** Null while the pattern is on its shelf. */
  dueBack: string | null;
};

type Found = { total: number; patterns: Pattern[] };

type Shelf = { id: string; name: string; hint: string };

const SHELVES: readonly Shelf[] = [
  { id: "all", name: "All shelves", hint: "Every pattern of the library, <b>new ones first</b>." },
  { id: "dresses", name: "Dresses", hint: "Sizes follow the maker's own chart, <b>not the shops</b>." },
  { id: "coats", name: "Coats", hint: "Most coats need <b>a walking foot</b>, which you can borrow." },
  { id: "children", name: "Children", hint: "Sizes are <b>heights in centimetres</b>." },
];

const PER_PAGE = 24;
const LONGEST_SEARCH = 120;

const count = new Intl.NumberFormat("en-IE");
const day = new Intl.DateTimeFormat("en-IE", { dateStyle: "medium", timeZone: "UTC" });

function element<T extends HTMLElement>(id: string, kind: new () => T): T {
  const found = document.getElementById(id);
  if (!(found instanceof kind)) throw new Error(`The page has no ${id}.`);
  return found;
}

const shelves = element("shelves", HTMLElement);
const shelfHint = element("shelf-hint", HTMLParagraphElement);
const form = element("search", HTMLFormElement);
const headline = element("headline", HTMLHeadingElement);
const list = element("patterns", HTMLUListElement);
const more = element("more", HTMLButtonElement);
const message = element("message", HTMLParagraphElement);

const ENTITIES: Record<string, string> = {
  "&": "&amp;",
  "<": "&lt;",
  ">": "&gt;",
  '"': "&quot;",
  "'": "&#39;",
};

function escapeHtml(text: string): string {
  return text.replace(/[&<>"']/g, (sign) => ENTITIES[sign] ?? sign);
}

/** The title with the words of the search marked in it. */
function withMarks(title: string, words: string[]): string {
  if (words.length === 0) return escapeHtml(title);
  const either = words.map((word) => RegExp.escape(word)).join("|");
  return title
    .split(new RegExp(`(${either})`, "iu"))
    .map((piece, n) => (n % 2 ? `<mark>${escapeHtml(piece)}</mark>` : escapeHtml(piece)))
    .join("");
}

function wordsOf(wanted: string): string[] {
  const words = wanted.split(/\s+/).filter((word) => word.length > 1);
  return words.sort((a, b) => b.length - a.length);
}

function currentSearch(): string {
  const wanted = new URLSearchParams(location.search).get("q") ?? "";
  return wanted.trim().slice(0, LONGEST_SEARCH);
}

function currentShelf(): Shelf {
  const id = location.hash.slice(1);
  return SHELVES.find((shelf) => shelf.id === id) ?? SHELVES[0]!;
}

async function find(
  wanted: string,
  shelf: Shelf,
  offset: number,
  signal: AbortSignal,
): Promise<Found> {
  const query = new URLSearchParams({ q: wanted, shelf: shelf.id, offset: String(offset) });
  const answer = await fetch(`/api/patterns?${query}&limit=${PER_PAGE}`, { signal });
  if (!answer.ok) throw new Error(`the search was answered with ${answer.status}`);
  return (await answer.json()) as Found;
}

async function borrow(pattern: Pattern, button: HTMLButtonElement) {
  button.disabled = true;
  message.textContent = "";
  try {
    const answer = await fetch(`/api/patterns/${encodeURIComponent(pattern.id)}/loan`, {
      method: "PUT",
    });
    if (answer.status === 401) {
      message.textContent = "Please sign in first.";
    } else if (answer.status === 409) {
      message.textContent = "Somebody was faster. This pattern is on loan now.";
      return;
    } else if (!answer.ok) {
      throw new Error(`the loan was answered with ${answer.status}`);
    } else {
      button.textContent = "Waiting for you at the desk";
      return;
    }
  } catch (error) {
    console.error("pattern not borrowed", error);
    message.textContent = "That did not work. Please try again.";
  }
  button.disabled = false;
}

function showShelves(current: Shelf) {
  shelves.replaceChildren(
    ...SHELVES.map((shelf) => {
      const link = document.createElement("a");
      link.href = `#${shelf.id}`;
      link.textContent = shelf.name;
      if (shelf === current) link.setAttribute("aria-current", "true");
      return link;
    }),
  );
  shelfHint.innerHTML = current.hint;
}

function showHeadline(wanted: string, total: number) {
  if (!wanted) {
    headline.textContent = `${count.format(total)} patterns`;
    return;
  }
  const words = `<em>${escapeHtml(wanted)}</em>`;
  headline.innerHTML =
    total === 0 ? `Nothing found for ${words}` : `${count.format(total)} found for ${words}`;
}

function row(pattern: Pattern, words: string[]): HTMLLIElement {
  const item = document.createElement("li");
  const title = document.createElement("h3");
  title.innerHTML = withMarks(pattern.title, words);
  const facts = document.createElement("p");
  facts.textContent = `${pattern.maker}, sizes ${pattern.sizes}`;
  item.append(title, facts);
  if (pattern.dueBack) {
    const loan = document.createElement("p");
    loan.textContent = `On loan until ${day.format(new Date(pattern.dueBack))}`;
    item.append(loan);
  } else {
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = "Borrow";
    button.addEventListener("click", () => void borrow(pattern, button));
    item.append(button);
  }
  return item;
}

let running = new AbortController();

/** Fills the page for the address as it is now, or adds the next patterns to the list. */
async function show(next = false) {
  running.abort();
  running = new AbortController();
  const { signal } = running;
  const wanted = currentSearch();
  const shelf = currentShelf();
  const words = wordsOf(wanted);
  if (!next) showShelves(shelf);
  more.disabled = true;
  message.textContent = "Looking…";
  try {
    const found = await find(wanted, shelf, next ? list.children.length : 0, signal);
    const rows = found.patterns.map((pattern) => row(pattern, words));
    if (next) list.append(...rows);
    else list.replaceChildren(...rows);
    showHeadline(wanted, found.total);
    more.hidden = rows.length === 0 || list.children.length >= found.total;
    message.textContent = "";
  } catch (error) {
    if (signal.aborted) return;
    console.error("search failed", error);
    message.textContent = "The search does not answer right now. Please try again.";
  }
  more.disabled = false;
}

function fillForm() {
  const field = form.elements.namedItem("q");
  if (field instanceof HTMLInputElement) field.value = currentSearch();
}

form.addEventListener("submit", (event) => {
  event.preventDefault();
  const address = new URL(location.href);
  address.searchParams.set("q", String(new FormData(form).get("q") ?? "").trim());
  history.pushState(null, "", address);
  void show();
});
more.addEventListener("click", () => void show(true));
window.addEventListener("popstate", () => {
  fillForm();
  void show();
});

fillForm();
void show();
