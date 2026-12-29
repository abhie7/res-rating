// Search, filter and sort the restaurant list. All values are computed at build time.
const form = document.getElementById('filters');
const list = document.getElementById('list');
const rows = [...list.children];
const { search } = document.querySelector('script[data-search]').dataset;

const fold = (s) =>
  s.toLowerCase().normalize('NFD').replace(/\p{M}/gu, '').replace(/\s+/g, ' ').trim();

// Until the full index arrives, search what is visible.
let texts = new Map(rows.map((row) => [row.dataset.id, fold(row.textContent)]));

const atLeast = (value, min) => !min || (value !== '' && Number(value) >= Number(min));
const atMost = (value, max) => !max || (value !== '' && Number(value) <= Number(max));

function matches({ dataset: d }, f) {
  return (
    fold(f.q ?? '').split(' ').every((word) => texts.get(d.id)?.includes(word)) &&
    (!f.cuisines.length || d.cuisine.split('|').some((c) => f.cuisines.includes(c))) &&
    (!f.city || d.city === f.city) &&
    atLeast(d.rating, f.min) &&
    atMost(d.rating, f.max) &&
    atMost(d.price, f.price && f.price * 100) &&
    atLeast(d.hygiene, f.hygiene) &&
    atLeast(d.vfm, f.vfm) &&
    (!f.since || d.last >= f.since) &&
    (!f.dishes || d.dishes !== '0')
  );
}

function compare(key, direction) {
  const sign = direction === 'asc' ? 1 : -1;
  return ({ dataset: { [key]: a } }, { dataset: { [key]: b } }) => {
    if (a === '' || b === '') return (a === '') - (b === ''); // unknown goes last
    return sign * (key === 'last' ? a.localeCompare(b) : a - b);
  };
}

function update() {
  const entries = [...new FormData(form)].filter(([, v]) => v !== '');
  const filters = Object.fromEntries(entries);
  filters.cuisines = entries.filter(([name]) => name === 'cuisine').map(([, v]) => v);
  const shown = rows.filter((row) => {
    row.hidden = !matches(row, filters);
    return !row.hidden;
  }).length;
  list.append(...rows.toSorted(compare(...filters.sort.split('-'))));

  document.getElementById('count').textContent = `${shown} shown`;
  document.getElementById('empty').classList.toggle('hidden', shown > 0);
  const { q, sort, cuisine, cuisines, ...rest } = filters; // these show for themselves
  const active = Object.keys(rest).length;
  document.getElementById('active').textContent = active ? `(${active} on)` : '';

  const query = new URLSearchParams(entries);
  if (sort === 'rating-desc') query.delete('sort');
  history.replaceState(null, '', query.size ? `?${query}` : location.pathname);
}

for (const [name, value] of new URLSearchParams(location.search)) {
  const field = form.elements[name];
  if (name === 'cuisine') {
    const box = form.querySelector(`[name="cuisine"][value="${CSS.escape(value)}"]`);
    if (box) box.checked = true;
  } else if (name === 'dishes') field.checked = true;
  else if (field) field.value = value;
}
if (!form.elements.sort.value) form.elements.sort.value = 'rating-desc';

let timer;
form.addEventListener('input', () => {
  clearTimeout(timer);
  timer = setTimeout(update, 120);
});
form.addEventListener('reset', () => setTimeout(update));
form.addEventListener('submit', (event) => {
  event.preventDefault();
  update();
});
update();

try {
  const response = await fetch(search);
  if (!response.ok) throw new Error(response.status);
  texts = new Map((await response.json()).map(([id, text]) => [id, fold(text)]));
  update();
} catch (error) {
  console.warn('Searching names only:', error);
}
