<script setup lang="ts">
import { computed, ref } from 'vue';

import { saveStop, type Stop } from './stops';

const props = defineProps<{ stop: Stop }>();
const emit = defineEmits<{ saved: []; cancel: [] }>();

const PLACES = ['the porch', 'the garage', 'a neighbour', 'the box at the gate'];

const draft = ref<Stop>({ ...props.stop });
const saving = ref(false);
const problem = ref('');

const changed = computed(
  () =>
    draft.value.street !== props.stop.street ||
    draft.value.town !== props.stop.town ||
    draft.value.loaves !== props.stop.loaves ||
    draft.value.leaveAt !== props.stop.leaveAt,
);

async function save() {
  saving.value = true;
  problem.value = '';
  try {
    await saveStop(draft.value);
    Object.assign(props.stop, draft.value);
    emit('saved');
  } catch {
    problem.value = 'The change was not saved. After eight in the evening the round is fixed.';
  } finally {
    saving.value = false;
  }
}

function usePlace(place: string) {
  draft.value.leaveAt = place;
}
</script>

<template>
  <form @submit.prevent="save">
    <h2>{{ stop.customer }}</h2>
    <p v-if="problem" role="alert">{{ problem }}</p>

    <fieldset :disabled="saving">
      <label>Street <input v-model.trim="draft.street" required /></label>
      <label>Town <input v-model.trim="draft.town" required /></label>
      <label>
        Loaves
        <input v-model.number="draft.loaves" type="number" min="1" max="40" required />
      </label>
      <label>Leave at <input v-model.trim="draft.leaveAt" maxlength="60" /></label>
      <p>
        <button v-for="place in PLACES" :key="place" type="button" @click="usePlace(place)">
          {{ place }}
        </button>
      </p>
    </fieldset>

    <button type="submit" :disabled="saving || !changed">Save</button>
    <button type="button" :disabled="saving" @click="emit('cancel')">Cancel</button>
  </form>
</template>

<style scoped>
form {
  background: #fbf5e9;
  display: grid;
  gap: 0.75rem;
  max-width: 28rem;
  padding: 1rem;
}

fieldset {
  border: 0;
  display: grid;
  gap: 0.75rem;
  padding: 0;
}
</style>
