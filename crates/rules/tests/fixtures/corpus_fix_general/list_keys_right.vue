<script setup lang="ts">
const lines = defineModel<Line[]>({ required: true });
function add() {
  lines.value = [...lines.value, { id: crypto.randomUUID(), text: "" }];
}
function remove(id: string) {
  lines.value = lines.value.filter((line) => line.id !== id);
}
</script>

<template>
  <LineEditor v-for="line in lines" :key="line.id" :line="line" @remove="remove(line.id)" />
  <button @click="add">Add a line</button>
  <Star v-for="n in 5" :key="n" />
</template>
