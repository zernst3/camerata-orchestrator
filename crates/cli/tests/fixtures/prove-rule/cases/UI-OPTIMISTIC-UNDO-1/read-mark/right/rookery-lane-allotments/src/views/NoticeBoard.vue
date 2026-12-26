<script setup lang="ts">
import { ref } from "vue";

import { useBoard, type Notice } from "../stores/board";

const board = useBoard();
void board.open();

const title = ref("");
const body = ref("");
const sending = ref(false);
const editing = ref<{ id: string; body: string }>();

const day = new Intl.DateTimeFormat("en-GB", { dateStyle: "medium", timeZone: "Europe/London" });

async function publish() {
  if (sending.value) return;
  sending.value = true;
  if (await board.publish(title.value, body.value)) {
    title.value = "";
    body.value = "";
  }
  sending.value = false;
}

async function save() {
  if (!editing.value || sending.value) return;
  sending.value = true;
  if (await board.changeText(editing.value.id, editing.value.body)) editing.value = undefined;
  sending.value = false;
}

function askAndRemove(notice: Notice) {
  if (window.confirm(`Delete "${notice.title}" for everyone?`)) void board.remove(notice.id);
}
</script>

<template>
  <main>
    <h1>Rookery Lane allotments</h1>
    <p v-if="board.problem" role="alert">
      {{ board.problem }}
      <button type="button" @click="board.dismissProblem()">Close</button>
    </p>
    <p v-if="board.loading">Loading the board…</p>
    <p v-if="board.nextWorkDay">
      You help with "{{ board.nextWorkDay.task }}" on {{ day.format(new Date(board.nextWorkDay.day)) }}.
    </p>

    <section aria-label="Notices">
      <h2>Notices ({{ board.unread }} new)</h2>
      <label>Search <input v-model="board.search" type="search" /></label>
      <label><input v-model="board.onlyUnread" type="checkbox" /> Only new ones</label>
      <article v-for="notice in board.shownNotices" :key="notice.id" :class="{ unread: !notice.read }">
        <h3>{{ notice.title }}</h3>
        <p>{{ notice.author_name }}, {{ day.format(new Date(notice.published_at)) }}</p>
        <form v-if="editing?.id === notice.id" @submit.prevent="save">
          <label>Text <textarea v-model="editing.body" required maxlength="4000" :disabled="sending" /></label>
          <button :disabled="sending">Save</button>
        </form>
        <p v-else>{{ notice.body }}</p>
        <button v-if="!notice.read" type="button" @click="board.markRead(notice.id)">Mark as read</button>
        <template v-if="notice.mine">
          <button type="button" :disabled="sending" @click="editing = { id: notice.id, body: notice.body }">
            Change
          </button>
          <button type="button" @click="askAndRemove(notice)">Delete</button>
        </template>
      </article>
    </section>

    <section aria-label="Work days">
      <h2>Work days</h2>
      <article v-for="workDay in board.workDays" :key="workDay.id">
        <h3>{{ workDay.task }}</h3>
        <p>{{ day.format(new Date(workDay.day)) }}, {{ workDay.helpers }} of {{ workDay.places }} helpers</p>
        <p v-if="workDay.helping">You are on the list.</p>
        <button v-else type="button" :disabled="workDay.helpers >= workDay.places" @click="board.help(workDay.id)">
          I will help
        </button>
      </article>
    </section>

    <form aria-label="New notice" @submit.prevent="publish">
      <h2>New notice</h2>
      <label>Title <input v-model="title" required maxlength="120" :disabled="sending" /></label>
      <label>Text <textarea v-model="body" required maxlength="4000" :disabled="sending" /></label>
      <button :disabled="sending">Publish</button>
    </form>
  </main>
</template>
