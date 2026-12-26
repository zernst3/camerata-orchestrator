<script setup lang="ts">
import { computed, ref } from "vue";
import { GROUP_SIZE, euros, groupPrice, tours } from "~/lib/tours";

useSeoMeta({
  title: "Tours for clubs and groups",
  description: "Work out what a tour costs for your cycling club and take the offer with you.",
});

const club = ref("");
const riders = ref(12);
const slug = ref(tours[0]?.slug ?? "");

const tour = computed(() => tours.find((one) => one.slug === slug.value));
const fits = computed(
  () =>
    Number.isInteger(riders.value) &&
    riders.value >= GROUP_SIZE.min &&
    riders.value <= GROUP_SIZE.max,
);

const saving = ref(false);
const problem = ref("");

async function downloadOffer() {
  if (!tour.value || !fits.value) return;
  saving.value = true;
  problem.value = "";
  try {
    const { saveOffer } = await import("~/lib/brochure");
    saveOffer(tour.value, club.value.trim(), riders.value);
  } catch (error) {
    console.error("offer could not be made", error);
    problem.value = "The offer can't be made right now. Please load the page again.";
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <main>
    <NuxtLink to="/">All tours</NuxtLink>
    <h1>Ride with your club</h1>
    <p>
      We take groups of {{ GROUP_SIZE.min }} to {{ GROUP_SIZE.max }} riders. From 16 riders on, the
      whole group pays a tenth less.
    </p>

    <form @submit.prevent="downloadOffer">
      <label>
        Name of the club
        <input v-model="club" required maxlength="60" autocomplete="organization" />
      </label>
      <label>
        Tour
        <select v-model="slug">
          <option v-for="one in tours" :key="one.slug" :value="one.slug">{{ one.name }}</option>
        </select>
      </label>
      <label>
        Riders
        <input
          v-model.number="riders"
          type="number"
          required
          :min="GROUP_SIZE.min"
          :max="GROUP_SIZE.max"
        />
      </label>
      <p v-if="tour && fits">The group pays {{ euros(groupPrice(tour, riders)) }}.</p>
      <button type="submit" :disabled="saving || !fits">
        {{ saving ? "One moment…" : "Offer as a PDF" }}
      </button>
      <p v-if="problem" role="alert">{{ problem }}</p>
    </form>
  </main>
</template>
