<script setup lang="ts">
defineProps<{ title: string }>();
</script>

<template>
  <article :class="$style.card">
    <h2 :class="$style.title">{{ title }}</h2>
  </article>
</template>

<style module>
.card {
  padding: 1rem;
}

.title {
  font-weight: 600;
}
</style>
