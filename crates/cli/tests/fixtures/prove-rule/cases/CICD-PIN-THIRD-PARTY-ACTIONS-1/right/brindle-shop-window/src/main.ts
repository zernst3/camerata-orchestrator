import { atTheBakery, openingLine } from "./opening.ts";

const loaves = [
  { name: "Seeded rye", grams: 900 },
  { name: "Potato and rosemary", grams: 700 },
  { name: "Oat batch", grams: 800 },
];

const open = document.querySelector("#open");
if (open) {
  open.textContent = openingLine(...atTheBakery(new Date()));
}

document.querySelector("#loaves")?.replaceChildren(
  ...loaves.map((loaf) => {
    const item = document.createElement("li");
    item.textContent = `${loaf.name}, ${loaf.grams} g`;
    return item;
  }),
);
