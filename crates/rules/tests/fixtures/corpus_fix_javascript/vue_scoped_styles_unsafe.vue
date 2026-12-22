<script setup lang="ts">
defineProps<{ title: string }>();
</script>

<template>
  <article class="card">
    <h2 class="title">{{ title }}</h2>
  </article>
</template>

<style>
.card {
  padding: 1rem;
}

.title {
  font-weight: 600;
}
</style>
