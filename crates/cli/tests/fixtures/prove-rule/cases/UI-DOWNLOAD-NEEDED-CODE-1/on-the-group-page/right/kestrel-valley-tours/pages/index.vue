<script setup lang="ts">
import { computed, ref } from "vue";
import { SEASON, euros, tours } from "~/lib/tours";

useSeoMeta({
  title: "Cycling holidays in the Kestrel Valley",
  description: "Guided cycling tours of three to six days, with luggage transport and good food.",
});

const longest = Math.max(...tours.map((tour) => tour.days));
const maxDays = ref(longest);
const shown = computed(() => tours.filter((tour) => tour.days <= maxDays.value));

const saving = ref(false);
const problem = ref("");

async function downloadProgramme() {
  saving.value = true;
  problem.value = "";
  try {
    const { saveProgramme } = await import("~/lib/brochure");
    saveProgramme(tours);
  } catch (error) {
    console.error("programme could not be made", error);
    problem.value = "The programme can't be made right now. Please load the page again.";
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <main>
    <header>
      <h1>See the valley from the saddle</h1>
      <p>Small groups, quiet roads and somebody else who carries the bags.</p>
    </header>

    <section aria-labelledby="tours">
      <h2 id="tours">Tours in {{ SEASON }}</h2>
      <label>
        At most {{ maxDays }} days
        <input v-model.number="maxDays" type="range" min="3" :max="longest" />
      </label>
      <ul>
        <li v-for="tour in shown" :key="tour.slug">
          <h3>{{ tour.name }}</h3>
          <p>{{ tour.text }}</p>
          <p>
            {{ tour.days }} days, {{ tour.kilometres }} km, {{ tour.climb }} m of climbing, from
            {{ euros(tour.price) }}
          </p>
        </li>
      </ul>
      <button type="button" :disabled="saving" @click="downloadProgramme">
        {{ saving ? "One moment…" : "All tours as a PDF" }}
      </button>
      <p v-if="problem" role="alert">{{ problem }}</p>
    </section>

    <footer>
      <p>
        You ride with a club?
        <NuxtLink to="/groups" :prefetch="false">Offers for groups</NuxtLink>
      </p>
      <p>Kestrel Valley Tours, Mill Lane 4. Call us on weekdays from 9 to 17.</p>
    </footer>
  </main>
</template>
