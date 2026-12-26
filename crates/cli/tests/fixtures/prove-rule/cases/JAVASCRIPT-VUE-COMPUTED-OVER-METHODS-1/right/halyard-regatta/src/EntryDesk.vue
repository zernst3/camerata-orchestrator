<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue';

import {
  allMembers,
  saveEntry,
  todaysEntries,
  type Entry,
  type Member,
  type Membership,
} from './members';

const TABS: { id: Membership; label: string }[] = [
  { id: 'full', label: 'Members' },
  { id: 'junior', label: 'Juniors' },
  { id: 'guest', label: 'Guests' },
];

const members = ref<Member[]>([]);
const loading = ref(true);
const problem = ref('');
const tab = ref<Membership>('full');
const search = ref('');

const entries = ref<Entry[]>([]);
const selected = ref<Member | null>(null);
const draft = reactive({ crew: 1, note: '' });
const saving = ref(false);

onMounted(async () => {
  try {
    [members.value, entries.value] = await Promise.all([allMembers(), todaysEntries()]);
  } catch {
    problem.value = 'The members and entries could not be loaded. Please reload the page.';
  } finally {
    loading.value = false;
  }
});

const matching = computed(() => {
  const words = search.value.trim().toLowerCase();
  return members.value
    .filter((member) => member.membership === tab.value)
    .filter((member) => fullName(member).toLowerCase().includes(words))
    .sort((a, b) => a.lastName.localeCompare(b.lastName));
});

const membersById = computed(() => new Map(members.value.map((member) => [member.id, member])));

function fullName(member: Member): string {
  return `${member.firstName} ${member.lastName}`;
}

/** 07700900123 is easier to read out as 07700 900 123. */
function spacedPhone(phone: string): string {
  return phone.replace(/^(\d{5})(\d{3})(\d+)$/, '$1 $2 $3');
}

const startList = computed(() =>
  entries.value
    .map((entry) => ({ entry, member: membersById.value.get(entry.memberId) }))
    .sort((a, b) => (a.member?.sailNumber ?? '').localeCompare(b.member?.sailNumber ?? '')),
);

function choose(member: Member) {
  const entry = entries.value.find((other) => other.memberId === member.id);
  selected.value = member;
  draft.crew = entry?.crew ?? 1;
  draft.note = entry?.note ?? '';
}

async function enter() {
  const member = selected.value;
  if (!member || saving.value) {
    return;
  }
  saving.value = true;
  problem.value = '';
  try {
    const saved = await saveEntry({ memberId: member.id, crew: draft.crew, note: draft.note });
    entries.value = [...entries.value.filter((e) => e.memberId !== saved.memberId), saved];
    if (selected.value?.id === member.id) {
      selected.value = null;
    }
  } catch {
    problem.value = `${fullName(member)} could not be entered. Please try again.`;
  } finally {
    saving.value = false;
  }
}
</script>

<template>
  <main>
    <h1>Entries for today</h1>
    <p v-if="problem" role="alert">{{ problem }}</p>

    <div class="columns">
      <section>
        <nav>
          <button
            v-for="{ id, label } in TABS"
            :key="id"
            type="button"
            :class="{ active: tab === id }"
            @click="tab = id"
          >
            {{ label }}
          </button>
        </nav>
        <input v-model="search" type="search" placeholder="Name" aria-label="Name" />

        <p v-if="loading">Loading the members…</p>
        <ul v-else class="people">
          <li v-for="member in matching" :key="member.id">
            <button type="button" @click="choose(member)">
              {{ fullName(member) }}
              <small>{{ member.sailNumber ?? 'no boat' }}, {{ spacedPhone(member.phone) }}</small>
            </button>
          </li>
        </ul>
      </section>

      <section>
        <form v-if="selected" @submit.prevent="enter">
          <h2>{{ fullName(selected) }}</h2>
          <label>
            People on board
            <input v-model.number="draft.crew" type="number" min="1" max="8" required />
          </label>
          <label>
            Note for the committee
            <textarea v-model="draft.note" rows="3" maxlength="300" />
          </label>
          <button type="submit" :disabled="saving">Enter</button>
          <button type="button" @click="selected = null">Cancel</button>
        </form>

        <h2>Start list</h2>
        <ol>
          <li v-for="{ entry, member } in startList" :key="entry.memberId">
            {{ member?.sailNumber ?? 'club boat' }}, {{ member ? fullName(member) : 'unknown' }},
            {{ entry.crew }} on board
            <em v-if="entry.note">{{ entry.note }}</em>
          </li>
        </ol>
      </section>
    </div>
  </main>
</template>

<style scoped>
.columns {
  display: grid;
  gap: 2rem;
  grid-template-columns: 1fr 1fr;
}
.people {
  height: 60vh;
  list-style: none;
  overflow-y: auto;
  padding: 0;
}
.active {
  border-bottom: 3px solid #1c4e80;
}
</style>
