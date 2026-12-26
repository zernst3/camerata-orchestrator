<script setup lang="ts">
const bookingName = useBookingName();
const hours = useOpeningHours();
</script>

<template>
  <div>
    <header>
      <NuxtLink to="/">Riverside Racquets</NuxtLink>
      <span>Hello, {{ bookingName }}</span>
    </header>
    <NuxtPage />
    <footer>
      <p v-for="day in hours" :key="day.weekday">
        {{ day.weekday }}: {{ day.from }} to {{ day.to }}
      </p>
    </footer>
  </div>
</template>
