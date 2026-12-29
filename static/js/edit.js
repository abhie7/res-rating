// Builds a prefilled GitHub issue from a form. Nothing here can write to the journal:
// GitHub signs the owner in, and the workflow checks who submitted.
const { repo, restaurants: restaurantsUrl, visits: visitsUrl } =
  document.querySelector('script[data-repo]').dataset;
const message = document.getElementById('message');
const MAX_URL = 7500; // GitHub answers 414 a little above 8,000 characters

const params = new URLSearchParams(location.search);
const op = params.get('op') ?? 'add-visit';
const id = params.get('id');
const form = document.querySelector(`form[data-op="${CSS.escape(op)}"]`);

function say(text) {
  message.textContent = text;
  message.classList.toggle('hidden', !text);
}

// ---- Drafts (IndexedDB) ----
const draftKey = id ? `${op}:${id}` : op;

function store(mode, action) {
  return new Promise((resolve, reject) => {
    const open = indexedDB.open('food-journal', 1);
    open.onupgradeneeded = () => open.result.createObjectStore('drafts', { keyPath: 'key' });
    open.onerror = () => reject(open.error);
    open.onsuccess = () => {
      const db = open.result;
      const tx = db.transaction('drafts', mode);
      const request = action(tx.objectStore('drafts'));
      tx.oncomplete = () => {
        db.close();
        resolve(request.result);
      };
      tx.onerror = tx.onabort = () => reject(tx.error);
    };
  });
}

// ---- Form values ----
const inputs = () => [...form.querySelectorAll('[name], [data-rating]')];
const nameOf = (input) => input.name || `rating:${input.dataset.rating}`;
const read = () => Object.fromEntries(inputs().map((i) => [nameOf(i), i.value.trim()]));
function fill(values) {
  for (const input of inputs()) {
    const value = values[nameOf(input)];
    if (value !== undefined) input.value = value;
  }
}

/** Always sent with an edit, and not a change in themselves. */
const IDENTITY = ['visit_id', 'version', 'restaurant_id', 'reason'];

/** The form's values as GitHub issue fields. For edits, only what changed. */
function issueFields(values, original) {
  const out = {};
  const ratings = [];
  for (const [name, value] of Object.entries(values)) {
    const changed = !original || value !== original[name];
    if (name.startsWith('rating:')) {
      if (original ? changed : value) ratings.push(`${name.slice(7)}: ${value || 'NA'}`);
    } else if (!original || IDENTITY.includes(name)) {
      out[name] = value;
    } else if (changed) {
      out[name] = value || '-';
    }
  }
  if (op === 'add-visit' || ratings.length) out.ratings = ratings.join('\n');
  return out;
}

function issueUrl(title, fields) {
  const query = new URLSearchParams({ template: `${op}.yml`, title });
  for (const [name, value] of Object.entries(fields)) if (value) query.set(name, value);
  return `https://github.com/${repo}/issues/new?${query}`;
}

// ---- Page ----
const load = async (url) => {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: ${response.status}`);
  return response.json();
};
let restaurants = [];
let visits = [];
let loadFailed = false;
try {
  [restaurants, visits] = await Promise.all([load(restaurantsUrl), load(visitsUrl)]);
} catch (error) {
  loadFailed = true;
  console.warn(error);
}
const restaurantName = (visit) => restaurants.find((r) => r.id === visit.restaurant_id)?.name;

// Two branches can share a name, so those are written with their address.
const optionFor = (r) =>
  restaurants.filter((x) => x.name === r.name).length > 1 ? `${r.name}, ${r.address}` : r.name;
const known = (text) =>
  restaurants.find((r) => optionFor(r).toLowerCase() === text.trim().toLowerCase());

/** True once the site already contains what the draft describes. */
function isPublished({ op, id, submittedAt, values: v }) {
  if (!submittedAt || loadFailed) return false;
  const visit = visits.find((x) => x.id === id);
  if (op === 'edit-visit') return visit?.version > Number(v.version);
  if (op === 'edit-restaurant') return false; // no version to compare, so the owner discards it
  if (op === 'delete-record') return ![...visits, ...restaurants].some((x) => x.id === id);
  // GitHub's clock and this device's may differ a little.
  const since = new Date(new Date(submittedAt) - 5 * 60_000).toISOString();
  return visits.some(
    (x) => x.created_at >= since && x.verdict === v.verdict && (x.visited_at ?? '') === v.visited_at,
  );
}

const LABELS = {
  'add-visit': (d) => `Visit to ${d.values.restaurant || 'a restaurant'}`,
  'edit-restaurant': (d) => `Changes to ${d.title}`,
  'edit-visit': (d) => `Edit to ${d.title}`,
  'delete-record': (d) => `Deletion of ${d.title}`,
};

async function showDrafts() {
  const box = document.getElementById('drafts');
  let drafts = await store('readonly', (s) => s.getAll());
  // Forms that no longer exist leave drafts nobody can open.
  const finished = (d) => !LABELS[d.op] || isPublished(d);
  for (const draft of drafts.filter(finished)) {
    await store('readwrite', (s) => s.delete(draft.key));
  }
  drafts = drafts.filter((d) => !finished(d));
  box.classList.toggle('hidden', !drafts.length);
  box.querySelector('ul').replaceChildren(
    ...drafts.map((draft) => {
      const row = document.createElement('li');
      row.className = 'flex items-center justify-between gap-4 py-2';
      const link = document.createElement('a');
      link.className = 'min-w-0 py-2 break-words underline underline-offset-4';
      link.href = `?${new URLSearchParams({ op: draft.op, ...(draft.id && { id: draft.id }) })}`;
      link.textContent =
        LABELS[draft.op](draft) + (draft.submittedAt ? ' (opened on GitHub, not published)' : '');
      const discard = document.createElement('button');
      discard.type = 'button';
      discard.className = 'shrink-0 py-2 text-cherry underline underline-offset-4';
      discard.textContent = 'Discard';
      discard.setAttribute('aria-label', `Discard ${link.textContent}`);
      discard.addEventListener('click', async () => {
        clearTimeout(saveTimer);
        await store('readwrite', (s) => s.delete(draft.key));
        if (draft.key === draftKey) location.reload();
        else showDrafts();
      });
      row.append(link, discard);
      return row;
    }),
  );
}

let saveTimer;
let title = '';
async function saveDraft(submittedAt = null) {
  clearTimeout(saveTimer);
  try {
    const draft = { key: draftKey, op, id, title, values: read(), submittedAt };
    await store('readwrite', (s) => s.put(draft));
    await showDrafts();
  } catch (error) {
    console.warn(error);
    say('This draft could not be saved on your device. Keep this page open until you submit.');
  }
}

/** Current values of the record being edited, or null if there is no such record. */
function prepare() {
  if (op === 'add-visit') {
    const chosen = restaurants.find((r) => r.id === params.get('restaurant'));
    return chosen ? { restaurant: optionFor(chosen) } : {};
  }
  const visit = visits.find((v) => v.id === id);
  const restaurant = restaurants.find((r) => r.id === id);
  if (op === 'edit-restaurant' && restaurant) {
    title = restaurant.name;
    return {
      restaurant_id: id,
      name: title,
      address: restaurant.address,
      city: restaurant.city,
      country: restaurant.country,
      cuisine: restaurant.cuisine.join(', '),
      coordinates: restaurant.latitude === null ? '' : `${restaurant.latitude}, ${restaurant.longitude}`,
      place_id: restaurant.external_place_id ?? '',
      reason: '',
    };
  }
  if (op === 'edit-visit' && visit) {
    title = restaurantName(visit);
    form.querySelector('[data-heading]').textContent = title;
    const values = {
      visit_id: visit.id,
      version: String(visit.version),
      visited_at: visit.visited_at ?? '',
      bill: visit.bill_amount_paise === null ? '' : String(visit.bill_amount_paise / 100),
      people: String(visit.people_count ?? ''),
      best_dishes: visit.best_dishes.join('\n'),
      verdict: visit.verdict,
      notes: visit.notes,
      reason: '',
    };
    for (const [name, hundredths] of Object.entries(visit.ratings))
      values[`rating:${name}`] = hundredths === null ? '' : String(hundredths / 100);
    return values;
  }
  if (op === 'delete-record' && (visit || restaurant)) {
    title = visit ? `visit to ${restaurantName(visit)}` : restaurant.name;
    form.querySelector('[data-heading]').textContent = `Delete ${title}?`;
    return { record_id: id, record_type: visit ? 'visit' : 'restaurant' };
  }
  return null;
}

const PLACE = ['address', 'city', 'country', 'cuisine', 'coordinates', 'place_id'];

function submit(original) {
  const values = read();
  const fields = issueFields(values, op.startsWith('edit-') ? original : null);
  if (op === 'add-visit') {
    if (!fields.ratings) return say('Rate at least one category.');
    const existing = known(values.restaurant);
    if (existing) {
      fields.restaurant = existing.id;
      for (const name of PLACE) delete fields[name];
    }
  }
  // A restaurant may be opened on GitHub unchanged, to add only a photo there.
  if (op === 'edit-visit' && Object.keys(fields).every((k) => IDENTITY.includes(k)))
    return say('Nothing has changed yet.');

  const heading = {
    'add-visit': `Add visit: ${values.restaurant}`,
    'edit-restaurant': `Edit restaurant: ${title}`,
    'edit-visit': `Edit visit: ${title}`,
    'delete-record': `Delete ${title}`,
  }[op];
  let url = issueUrl(heading, fields);
  let note = `Press Create on GitHub to finish, signed in as ${repo.split('/')[0]}. The site updates a few minutes later.`;
  if (url.length > MAX_URL && fields.notes) {
    const { notes, ...rest } = fields;
    url = issueUrl(heading, rest);
    note = 'Your notes are too long for the link, so they were copied. Paste them into Notes on GitHub, then press Create.';
    navigator.clipboard.writeText(notes).catch(() => {
      say('Your notes are too long for the link and could not be copied. Copy them from this page into Notes on GitHub, then press Create.');
    });
  }
  if (url.length > MAX_URL)
    return say('This is too long to send to GitHub. Shorten the verdict or the dishes.');
  say(note);
  open(url, '_blank', 'noopener');
  saveDraft(new Date().toISOString());
}

// ---- Place lookup. Swap this function to change provider. ----
async function searchPlaces(text, signal) {
  const query = new URLSearchParams({ q: text, limit: 5, lat: 12.97, lon: 77.59 });
  const response = await fetch(`https://photon.komoot.io/api/?${query}`, { signal });
  if (!response.ok) throw new Error(response.status);
  return (await response.json()).features
    .filter((f) => f.properties.name)
    .map(({ properties: p, geometry }) => ({
      name: p.name,
      address:
        // Neighbouring areas often repeat, as in "Ashok Nagar, Ashokanagar".
        [[p.housenumber, p.street].filter(Boolean).join(' '), p.district ?? p.locality]
          .filter(Boolean)
          .join(', '),
      city: p.city ?? p.county ?? '',
      country: p.country ?? '',
      coordinates: `${geometry.coordinates[1]}, ${geometry.coordinates[0]}`,
      place_id: `osm:${p.osm_type}${p.osm_id}`,
    }));
}

function setUpLookup(input) {
  const list = form.querySelector('[data-suggestions]');
  const status = form.querySelector('[data-status]');
  let timer;
  let request;
  const close = () => list.classList.add('hidden');

  function suggestion(name, detail, onPick) {
    const button = document.createElement('button');
    button.type = 'button';
    button.className =
      'block w-full px-3 py-2.5 text-left hover:bg-edge focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-lemon';
    const strong = document.createElement('strong');
    strong.textContent = name;
    button.append(strong, ` ${detail}`);
    button.addEventListener('click', () => {
      clearTimeout(timer);
      request?.abort();
      onPick();
      close();
      showNewPlace();
      saveDraft();
    });
    const row = document.createElement('li');
    row.append(button);
    return row;
  }

  input.addEventListener('input', () => {
    clearTimeout(timer);
    request?.abort();
    // The looked-up location belongs to the place picked before.
    if (op === 'add-visit') fill({ coordinates: '', place_id: '' });
    showNewPlace();
    const text = input.value.trim();
    if (text.length < 3) return close();

    const mine =
      op === 'add-visit'
        ? restaurants
            .filter((r) => r.name.toLowerCase().includes(text.toLowerCase()))
            .map((r) =>
              suggestion(r.name, `${r.address} (in the journal)`, () => {
                input.value = optionFor(r);
                status.textContent = 'Already in the journal. Just add your ratings.';
              }),
            )
        : [];
    const show = (rows) => {
      list.replaceChildren(...mine, ...rows);
      list.classList.toggle('hidden', !list.children.length);
    };
    show([]);

    timer = setTimeout(async () => {
      request = new AbortController();
      const { signal } = request;
      try {
        const found = await searchPlaces(text, AbortSignal.any([signal, AbortSignal.timeout(5000)]));
        show(
          found.map((place) =>
            suggestion(place.name, [place.address, place.city].filter(Boolean).join(', '), () => {
              fill({ ...place, restaurant: place.name });
              status.textContent = 'Filled in. Check the details below.';
            }),
          ),
        );
        status.textContent =
          found.length || mine.length
            ? 'Pick a match, or fill it in yourself.'
            : 'No match. Fill in the details yourself.';
      } catch (error) {
        if (signal.aborted) return; // replaced by newer typing
        status.textContent = 'Place lookup is unavailable. Fill in the details yourself.';
      }
    }, 300);
  });

  // A hand-typed address no longer matches the looked-up point on the map.
  form.elements.address.addEventListener('input', () => fill({ coordinates: '', place_id: '' }));
}

/** Address fields appear only for a restaurant the journal doesn't have yet. */
function showNewPlace() {
  const box = form.querySelector('[data-new-place]');
  if (!box) return;
  const name = form.elements.restaurant.value;
  box.hidden = !name.trim() || Boolean(known(name));
  box.disabled = box.hidden;
}

async function start() {
  if (!form) return location.replace(location.pathname);
  document.getElementById('title').textContent = {
    'edit-visit': 'Edit visit',
    'edit-restaurant': 'Edit restaurant',
    'delete-record': 'Delete',
  }[op] ?? 'Add a review';
  const original = prepare();
  if (!original) {
    form.querySelector('button').disabled = true;
    say(loadFailed ? 'The journal data did not load. Check your connection and reload.' : 'That record does not exist. It may have been deleted.');
    await showDrafts();
    return;
  }
  fill(original);
  await showDrafts();
  const draft = await store('readonly', (s) => s.get(draftKey));
  if (draft && op === 'edit-visit' && draft.values.version !== original.version) {
    say('The visit changed after you saved this draft, so the current version is shown. Discard the draft or redo your edit.');
  } else if (draft && !params.has('restaurant')) {
    fill(draft.values);
    say('Draft restored. It is not published.');
  }

  for (const input of form.querySelectorAll('[type="date"]'))
    input.max = new Date().toLocaleDateString('en-CA');
  form.addEventListener('input', () => {
    clearTimeout(saveTimer);
    saveTimer = setTimeout(saveDraft, 400);
  });
  form.addEventListener('submit', (event) => {
    event.preventDefault();
    submit(original);
  });
  const button = form.querySelector('button:not([type="button"])');
  const online = () => {
    button.disabled = !navigator.onLine;
    button.textContent = navigator.onLine ? 'Continue on GitHub' : 'Go online to submit';
  };
  addEventListener('online', online);
  addEventListener('offline', online);
  online();
  const lookup = form.querySelector('[data-lookup]');
  if (lookup) setUpLookup(lookup);
  showNewPlace();
  form.classList.remove('hidden');
}

start().catch((error) => {
  console.error(error);
  form?.classList.remove('hidden');
  say('Drafts are unavailable in this browser. You can still use the GitHub forms directly.');
});
