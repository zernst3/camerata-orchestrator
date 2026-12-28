const note = document.querySelector('#note');
const times = document.querySelector('#times');

async function show() {
  const from = dayjs().startOf('day').toISOString();
  const answer = await fetch(`/api/taken?from_day=${encodeURIComponent(from)}`);
  if (!answer.ok) throw new Error(`status ${answer.status}`);
  const taken = await answer.json();
  times.replaceChildren(
    ...taken.map((slot) => {
      const line = document.createElement('li');
      const day = dayjs(slot.starts_at).format('ddd D MMM, HH:mm');
      line.textContent = slot.closed ? `${day} (closed)` : day;
      return line;
    }),
  );
  note.textContent = taken.length ? 'These times are gone.' : 'The whole week is free.';
}

show().catch(() => {
  note.textContent = 'The board could not be loaded. Please try again later.';
});
