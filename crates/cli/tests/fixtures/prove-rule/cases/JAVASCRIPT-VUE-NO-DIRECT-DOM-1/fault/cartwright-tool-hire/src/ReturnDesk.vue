<script setup lang="ts">
import { computed, nextTick, onMounted, ref, useTemplateRef } from 'vue';

import { findRental, takeBack, type Condition, type Rental } from './rentals';

const CONDITIONS: { id: Condition; label: string }[] = [
  { id: 'fine', label: 'Fine' },
  { id: 'dirty', label: 'Needs cleaning' },
  { id: 'damaged', label: 'Damaged' },
];

const euros = new Intl.NumberFormat('en-IE', { style: 'currency', currency: 'EUR' });

const label = ref('');
const searching = ref(false);
const rental = ref<Rental | null>(null);
const condition = ref<Condition>('fine');
const remark = ref('');
const photo = ref<File | null>(null);
const message = ref('');

const labelField = useTemplateRef<HTMLInputElement>('labelField');
const photoField = useTemplateRef<HTMLInputElement>('photoField');
const help = useTemplateRef<HTMLDialogElement>('help');

/** Something damaged is only taken back with a few words about it. */
const complete = computed(() => condition.value !== 'damaged' || remark.value.trim().length > 4);

onMounted(() => labelField.value?.focus());

function pickPhoto(event: Event) {
  photo.value = (event.target as HTMLInputElement).files?.[0] ?? null;
}

function removePhoto() {
  photo.value = null;
  if (photoField.value) {
    photoField.value.value = '';
  }
}

async function search() {
  const wanted = label.value.trim();
  searching.value = true;
  message.value = '';
  try {
    rental.value = await findRental(wanted);
    if (!rental.value) {
      message.value = `Nothing is out under ${wanted}.`;
    }
  } catch {
    message.value = 'The search did not work. Please try again.';
  } finally {
    searching.value = false;
  }
}

async function finish(current: Rental) {
  const button = document.getElementById('take-back') as HTMLButtonElement;
  button.disabled = true;
  button.textContent = 'Saving…';
  message.value = '';
  try {
    const { refundCents } = await takeBack(current.id, {
      condition: condition.value,
      remark: remark.value,
      photo: photo.value,
    });
    message.value = `${current.customer} gets ${euros.format(refundCents / 100)} back.`;
    if (rental.value?.id === current.id) {
      await startOver();
    }
  } catch {
    message.value = `${current.tool} could not be taken back. Please try again.`;
  } finally {
    button.disabled = false;
    button.textContent = 'Take back';
  }
}

/** Clears the desk for the next customer. */
async function startOver() {
  rental.value = null;
  label.value = '';
  condition.value = 'fine';
  remark.value = '';
  photo.value = null;
  await nextTick();
  labelField.value?.focus();
}
</script>

<template>
  <main>
    <h1>Returns</h1>

    <form @submit.prevent="search">
      <label>
        Number on the tool
        <input ref="labelField" v-model="label" required :disabled="rental !== null" />
      </label>
      <button type="submit" :disabled="searching || rental !== null">Find</button>
      <button type="button" @click="help?.showModal()">Where is the number?</button>
    </form>

    <p v-if="message" role="status">{{ message }}</p>

    <form v-if="rental" class="return" @submit.prevent="finish(rental)">
      <h2>{{ rental.tool }}</h2>
      <p>
        {{ rental.customer }}, deposit {{ euros.format(rental.depositCents / 100) }}
        <strong v-if="rental.daysLate > 0">{{ rental.daysLate }} days late</strong>
      </p>

      <fieldset>
        <legend>Condition</legend>
        <label v-for="{ id, label: text } in CONDITIONS" :key="id">
          <input v-model="condition" type="radio" name="condition" :value="id" />
          {{ text }}
        </label>
      </fieldset>

      <label>
        Remark
        <textarea v-model="remark" rows="3" maxlength="400" />
      </label>

      <label>
        Photo
        <input ref="photoField" type="file" accept="image/*" @change="pickPhoto" />
      </label>
      <button v-if="photo" type="button" @click="removePhoto">Remove the photo</button>

      <button type="button" @click="startOver">Another tool</button>
      <button id="take-back" type="submit" :disabled="!complete">Take back</button>
    </form>

    <dialog ref="help">
      <p>On the grip, under the bar code. It starts with CT.</p>
      <form method="dialog"><button>Close</button></form>
    </dialog>
  </main>
</template>

<style scoped>
.return {
  border-top: 1px solid #cfcabd;
  display: grid;
  gap: 1rem;
  max-width: 32rem;
}
</style>
