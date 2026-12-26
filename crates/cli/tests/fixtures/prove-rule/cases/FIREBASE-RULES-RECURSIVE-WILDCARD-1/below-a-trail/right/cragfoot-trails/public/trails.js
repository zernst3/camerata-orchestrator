/** The website of Cragfoot Trails: the trails, what walkers report about them, and their contacts. */
import { initializeApp } from "https://www.gstatic.com/firebasejs/13.5.1/firebase-app.js";
import {
  initializeAppCheck,
  ReCaptchaEnterpriseProvider,
} from "https://www.gstatic.com/firebasejs/13.5.1/firebase-app-check.js";
import {
  createUserWithEmailAndPassword,
  getAuth,
  onAuthStateChanged,
  signInWithEmailAndPassword,
  signOut,
} from "https://www.gstatic.com/firebasejs/13.5.1/firebase-auth.js";
import {
  addDoc,
  collection,
  doc,
  getDoc,
  getDocs,
  getFirestore,
  limit,
  orderBy,
  query,
  serverTimestamp,
  setDoc,
} from "https://www.gstatic.com/firebasejs/13.5.1/firebase-firestore.js";

/** Hosting answers this address with the settings of the project it runs in. */
const settings = await (await fetch("/__/firebase/init.json")).json();
const app = initializeApp(settings);
initializeAppCheck(app, {
  provider: new ReCaptchaEnterpriseProvider("6LcragfootTrailsWebsiteKey"),
  isTokenAutoRefreshEnabled: true,
});
const auth = getAuth(app);
const db = getFirestore(app);

const page = {
  message: document.querySelector("#message"),
  trails: document.querySelector("#trails"),
  trail: document.querySelector("#trail"),
  report: document.querySelector("#report"),
  door: document.querySelector("#door"),
  walker: document.querySelector("#walker"),
};

let open = null;

function say(text) {
  page.message.textContent = text;
}

/** Runs what a click started and tells the visitor when it did not work. */
async function attempt(work, sorry) {
  say("");
  try {
    await work();
  } catch (error) {
    console.error(sorry, error);
    say(sorry);
  }
}

function item(text) {
  const line = document.createElement("li");
  line.textContent = text;
  return line;
}

/** Naismith's old rule: an hour for 5 km, and another one for 600 m uphill. */
function walkingTime({ km, climb }) {
  const minutes = Math.round((km / 5 + climb / 600) * 12) * 5;
  return `${Math.floor(minutes / 60)} h ${String(minutes % 60).padStart(2, "0")}`;
}

async function showTrails() {
  const found = await getDocs(query(collection(db, "trails"), orderBy("name"), limit(100)));
  page.trails.replaceChildren(
    ...found.docs.map((entry) => {
      const line = document.createElement("li");
      const button = document.createElement("button");
      button.textContent = `${entry.get("name")}, ${entry.get("km")} km`;
      button.addEventListener("click", () =>
        attempt(() => showTrail(entry.id, entry.data()), "This trail can't be shown right now."),
      );
      line.append(button);
      return line;
    }),
  );
}

async function showTrail(id, trail) {
  open = id;
  page.trail.hidden = false;
  page.trail.querySelector("h2").textContent = trail.name;
  page.trail.querySelector(".facts").textContent =
    `${trail.km} km, ${trail.climb} m uphill, about ${walkingTime(trail)}`;
  await Promise.all([showPictures(id), showReports(id)]);
}

async function showPictures(id) {
  const pictures = await getDocs(query(collection(db, "trails", id, "pictures"), limit(12)));
  if (open !== id) return;
  page.trail.querySelector(".pictures").replaceChildren(
    ...pictures.docs.map((entry) => {
      const picture = new Image(320, 240);
      picture.src = entry.get("address");
      picture.alt = entry.get("caption");
      picture.loading = "lazy";
      return picture;
    }),
  );
}

async function showReports(id) {
  const list = page.trail.querySelector(".reports");
  if (!auth.currentUser) {
    list.replaceChildren(item("Please sign in to read what walkers saw today."));
    return;
  }
  const found = await getDocs(
    query(collection(db, "trails", id, "reports"), orderBy("seenAt", "desc"), limit(10)),
  );
  if (open !== id) return;
  const day = new Intl.DateTimeFormat("en-GB", { dateStyle: "medium", timeStyle: "short" });
  list.replaceChildren(
    ...found.docs.map((entry) => {
      const { state, text, seenAt } = entry.data();
      return item(`${day.format(seenAt.toDate())}: ${state}. ${text}`);
    }),
  );
}

page.report.addEventListener("submit", (event) => {
  event.preventDefault();
  const form = new FormData(page.report);
  const trail = open;
  attempt(async () => {
    await addDoc(collection(db, "trails", trail, "reports"), {
      walkerId: auth.currentUser.uid,
      state: form.get("state"),
      text: form.get("text").trim(),
      seenAt: serverTimestamp(),
    });
    page.report.reset();
    await showReports(trail);
  }, "The report was not sent. Please try again.");
});

page.door.addEventListener("submit", (event) => {
  event.preventDefault();
  const form = new FormData(page.door);
  const way =
    event.submitter?.value === "new" ? createUserWithEmailAndPassword : signInWithEmailAndPassword;
  attempt(async () => {
    await way(auth, form.get("email"), form.get("password"));
    page.door.reset();
  }, "That did not work. Please check the address and the password.");
});

page.walker.addEventListener("submit", (event) => {
  event.preventDefault();
  const form = Object.fromEntries(new FormData(page.walker));
  attempt(async () => {
    await setDoc(doc(db, "walkers", auth.currentUser.uid), form);
    say("Saved. Have a good walk!");
  }, "Your contact was not saved. Please try again.");
});

document.querySelector("#leave").addEventListener("click", () => {
  attempt(() => signOut(auth), "You are still signed in. Please try again.");
});

async function fillWalker(user) {
  const saved = (await getDoc(doc(db, "walkers", user.uid))).data() ?? {};
  for (const [name, value] of Object.entries(saved)) page.walker.elements[name].value = value;
}

onAuthStateChanged(auth, (user) => {
  page.door.hidden = Boolean(user);
  page.walker.hidden = !user;
  page.report.hidden = !user;
  page.walker.reset();
  attempt(async () => {
    await Promise.all([user && fillWalker(user), open && showReports(open)]);
  }, "Your data can't be loaded right now.");
});

await attempt(showTrails, "The trails can't be shown right now. Please try again later.");
