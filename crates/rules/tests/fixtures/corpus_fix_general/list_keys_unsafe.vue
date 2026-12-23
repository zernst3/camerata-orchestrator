<script setup lang="ts">
const lines = defineModel<Line[]>({ required: true });
function remove(index: number) {
  lines.value = lines.value.filter((_, n) => n !== index);
}
</script>

<template>
  <LineEditor v-for="(line, i) in lines" :key="i" :line="line" @remove="remove(i)" />
</template>
