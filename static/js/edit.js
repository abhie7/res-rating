// The owner's forms. Saving works like this:
//   1. read the current data from GitHub
//   2. let the journal's own Rust code (as WebAssembly) check and apply the change
//   3. commit the result, which starts the publishing workflow
//   4. keep the finished pages in this browser, so the owner sees them straight away
// `site serve` answers steps 1 and 3 itself, so a trial never touches GitHub.
const { base } = document.querySelector('script[data-base]').dataset;
const { restaurants: restaurantsUrl, visits: visitsUrl } =
  document.querySelector('script[data-restaurants]').dataset;
const context = JSON.parse(document.getElementById('context').textContent);
const local = context.api.startsWith('/');
const message = document.getElementById('message');

const params = new URLSearchParams(location.search);
const op = params.get('op') ?? 'add-visit';
const id = params.get('id');
const form = document.querySelector(`form[data-op="${CSS.escape(op)}"]`);

function say(text) {
  message.textContent = text;
  message.classList.toggle('hidden', !text);
  if (text) message.scrollIntoView({ block: 'nearest' });
}

// ---- Drafts (IndexedDB) ----
const draftKey = id ? `${op}:${id}` : op;
// Chosen before saving, so a repeated save can't add the same review twice.
let newId = crypto.randomUUID();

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
const inputs = () =>
  [...form.querySelectorAll('[name], [data-rating]')].filter((i) => i.type !== 'file' && i.type !== 'checkbox');
const nameOf = (input) => input.name || `rating:${input.dataset.rating}`;
const read = () => Object.fromEntries(inputs().map((i) => [nameOf(i), i.value.trim()]));
function fill(values) {
  for (const input of inputs()) {
    const value = values[nameOf(input)];
    if (value !== undefined) input.value = value;
  }
}

// ---- The journal as it was when this page was drawn ----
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

const LABELS = {
  'add-visit': (d) => `Visit to ${d.values.restaurant || 'a restaurant'}`,
  'edit-visit': (d) => `Visit to ${d.title}, edited`,
  'edit-restaurant': (d) => `${d.title}, edited`,
};

async function showDrafts() {
  const box = document.getElementById('drafts');
  const all = await store('readonly', (s) => s.getAll());
  // Forms that no longer exist leave drafts nobody can open.
  const drafts = all.filter((d) => LABELS[d.op]);
  for (const draft of all.filter((d) => !LABELS[d.op]))
    await store('readwrite', (s) => s.delete(draft.key));
  box.classList.toggle('hidden', !drafts.length);
  box.querySelector('ul').replaceChildren(
    ...drafts.map((draft) => {
      const row = document.createElement('li');
      row.className = 'flex items-center justify-between gap-4 py-2';
      const link = document.createElement('a');
      link.className = 'min-w-0 py-2 break-words underline underline-offset-4';
      link.href = `?${new URLSearchParams({ op: draft.op, ...(draft.id && { id: draft.id }) })}`;
      link.textContent = LABELS[draft.op](draft);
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
async function saveDraft() {
  clearTimeout(saveTimer);
  if (!LABELS[op]) return;
  try {
    const draft = { key: draftKey, op, id, newId, title, values: read() };
    await store('readwrite', (s) => s.put(draft));
    await showDrafts();
  } catch (error) {
    console.warn(error);
    say('This draft could not be kept on your device. Stay on this page until you save.');
  }
}

/** Links from a restaurant's details to its ratings. */
function showVisits({ id: restaurant }) {
  const links = visits
    .filter((v) => v.restaurant_id === restaurant)
    .sort((a, b) => (b.visited_at ?? '').localeCompare(a.visited_at ?? ''))
    .map((v) => {
      const date = v.visited_at
        ? new Date(v.visited_at).toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: 'numeric', timeZone: 'UTC' })
        : 'date not recorded';
      return [`Edit ratings, ${date}`, { op: 'edit-visit', id: v.id }];
    });
  links.push([links.length ? 'Rate another visit' : 'Rate a visit', { op: 'add-visit', restaurant }]);
  form.querySelector('[data-visits]').replaceChildren(
    ...links.map(([text, query]) => {
      const link = document.createElement('a');
      link.className = 'inline-block py-2 underline underline-offset-4';
      link.href = `?${new URLSearchParams(query)}`;
      link.textContent = text;
      const row = document.createElement('li');
      row.append(link);
      return row;
    }),
  );
}

/** Starting values of the form, or null if there is no such record. */
function prepare() {
  if (op === 'rename-cuisine') {
    form.elements.from.append(...usedCuisines().map((name) => new Option(name)));
    return {};
  }
  if (op === 'add-visit') {
    const chosen = restaurants.find((r) => r.id === params.get('restaurant'));
    return chosen ? { restaurant: optionFor(chosen) } : {};
  }
  const visit = visits.find((v) => v.id === id);
  const restaurant = restaurants.find((r) => r.id === id);
  if (op === 'edit-restaurant' && restaurant) {
    title = restaurant.name;
    form.querySelector('[data-remove-photo]').hidden = !restaurant.image;
    showVisits(restaurant);
    return {
      name: title,
      address: restaurant.address,
      city: restaurant.city,
      country: restaurant.country,
      cuisine: restaurant.cuisine.join(', '),
      coordinates: restaurant.latitude === null ? '' : `${restaurant.latitude}, ${restaurant.longitude}`,
      place_id: restaurant.external_place_id ?? '',
    };
  }
  if (op === 'edit-visit' && visit) {
    title = restaurantName(visit);
    form.querySelector('[data-heading]').textContent = title;
    const values = {
      version: String(visit.version),
      visited_at: visit.visited_at ?? '',
      bill: visit.bill_amount_paise === null ? '' : String(visit.bill_amount_paise / 100),
      people: String(visit.people_count ?? ''),
      overall: String(visit.legacy_overall_rating ?? ''),
      best_dishes: visit.best_dishes.join('\n'),
      verdict: visit.verdict,
      notes: visit.notes,
    };
    for (const [name, hundredths] of Object.entries(visit.ratings))
      values[`rating:${name}`] = hundredths === null ? '' : String(hundredths / 100);
    return values;
  }
  if (op === 'delete-record' && (visit || restaurant)) {
    title = visit ? `visit to ${restaurantName(visit)}` : restaurant.name;
    form.querySelector('[data-heading]').textContent = `Delete ${title}?`;
    return {};
  }
  return null;
}

// ---- The key ----
const KEY = 'food-journal-key';
const getKey = () => localStorage.getItem(KEY);

class KeyError extends Error {}

/** One GitHub GraphQL request. */
async function github(query, variables, key = getKey()) {
  let response;
  try {
    response = await fetch(context.api, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', ...(!local && { Authorization: `Bearer ${key}` }) },
      body: JSON.stringify({ query, variables }),
      signal: AbortSignal.timeout(60_000),
    });
  } catch {
    throw new Error('GitHub could not be reached. Nothing is lost: your draft is on this device. Try again.');
  }
  if (response.status === 401) throw new KeyError('The key is wrong or has expired. Create a new one.');
  if (!response.ok) throw new Error(`GitHub answered with an error (${response.status}). Try again in a minute.`);
  const { data, errors } = await response.json();
  if (errors?.length) {
    const error = new Error(errors[0].message);
    error.type = errors[0].type;
    throw error;
  }
  return data;
}

const [owner, name] = context.repo.split('/');

async function fetchData(key) {
  const file = (path) => `object(expression: "main:data/${path}.json") { ... on Blob { text isTruncated } }`;
  const { repository } = await github(
    `query ($owner: String!, $name: String!) {
      repository(owner: $owner, name: $name) {
        viewerPermission
        ref(qualifiedName: "refs/heads/main") { target { oid } }
        restaurants: ${file('restaurants')}
        visits: ${file('visits')}
        categories: ${file('categories')}
      }
    }`,
    { owner, name },
    key,
  );
  if (!['ADMIN', 'MAINTAIN', 'WRITE'].includes(repository?.viewerPermission))
    throw new KeyError(`This key can't change ${context.repo}. Create it while signed in as ${owner}.`);
  const texts = ['restaurants', 'visits', 'categories'].map((n) => {
    const blob = repository[n];
    if (!blob?.text || blob.isTruncated) throw new Error(`GitHub did not return all of ${n}.json.`);
    return [n, blob.text];
  });
  return { head: repository.ref.target.oid, ...Object.fromEntries(texts) };
}

function setUpLock() {
  if (local) return;
  const unlock = document.getElementById('unlock');
  const show = () => {
    unlock.classList.toggle('hidden', Boolean(getKey()));
    document.getElementById('unlocked').classList.toggle('hidden', !getKey());
    showButton();
  };
  unlock.addEventListener('submit', async (event) => {
    event.preventDefault();
    const button = unlock.querySelector('button');
    const key = unlock.elements.key.value.trim();
    button.disabled = true;
    say('Checking the key…');
    try {
      await fetchData(key);
      localStorage.setItem(KEY, key);
      unlock.reset();
      say('Unlocked.');
    } catch (error) {
      say(error.message);
    }
    button.disabled = false;
    show();
  });
  document.getElementById('lock').addEventListener('click', () => {
    localStorage.removeItem(KEY);
    say('Locked. The key is gone from this device.');
    show();
  });
  show();
}

// ---- Saving ----
let journal;
/** Runs the Rust `save` function on a request and returns its answer. */
async function apply(request) {
  journal ??= WebAssembly.instantiateStreaming(fetch(context.wasm));
  let exports;
  try {
    ({ exports } = (await journal).instance);
  } catch (error) {
    journal = undefined;
    throw new Error('Part of the editor did not load. Reload the page and try again.', { cause: error });
  }
  const input = new TextEncoder().encode(JSON.stringify(request));
  const at = exports.reserve(input.length);
  new Uint8Array(exports.memory.buffer, at, input.length).set(input);
  const reply = exports.save(at, input.length);
  const length = new DataView(exports.memory.buffer).getUint32(reply, true);
  return JSON.parse(new TextDecoder().decode(new Uint8Array(exports.memory.buffer, reply + 4, length)));
}

/** Shrinks a photo. Redrawing it also drops its metadata, such as where it was taken. */
async function shrink(file) {
  let picture;
  try {
    picture = await createImageBitmap(file);
  } catch {
    throw new Error('This browser can\'t read that photo. Try a JPEG or PNG.');
  }
  const scale = Math.min(1, 1200 / Math.max(picture.width, picture.height));
  const canvas = document.createElement('canvas');
  canvas.width = Math.round(picture.width * scale);
  canvas.height = Math.round(picture.height * scale);
  const pen = canvas.getContext('2d');
  pen.fillStyle = '#fff'; // JPEG has no transparency
  pen.fillRect(0, 0, canvas.width, canvas.height);
  pen.drawImage(picture, 0, 0, canvas.width, canvas.height);
  const blob = await new Promise((resolve) => canvas.toBlob(resolve, 'image/jpeg', 0.8));
  if (!blob) throw new Error('The photo could not be prepared. Try a smaller one.');
  return new Uint8Array(await blob.arrayBuffer());
}

function toBase64(bytes) {
  let text = '';
  for (let i = 0; i < bytes.length; i += 8192) text += String.fromCharCode(...bytes.subarray(i, i + 8192));
  return btoa(text);
}

/** Keeps the finished pages in this browser until the real ones are published. */
async function keepPreview(saved, photo) {
  if (!navigator.serviceWorker?.controller) return false;
  const live = await fetch(`${base}/version.json`, { cache: 'no-store' })
    .then((r) => r.json())
    .catch(() => null);
  const cache = await caches.open('preview-food-journal');
  const before = await (await cache.match(`${base}/preview.json`))?.json();
  const older = [...(before ? [...before.older, before.version] : []), live].filter(Boolean);
  const put = (path, body, type) =>
    cache.put(encodeURI(`${base}/${path.replace(/index\.html$/, '')}`), new Response(body, { headers: { 'Content-Type': type } }));
  await Promise.all(
    Object.entries(saved.pages)
      .filter(([path]) => path !== 'version.json')
      .map(([path, body]) =>
        put(path, body, path.endsWith('.json') ? 'application/json' : 'text/html; charset=utf-8'),
      ),
  );
  if (photo) await put(`assets/${photo.name}`, photo.bytes, 'image/jpeg');
  await put(
    'preview.json',
    JSON.stringify({ version: saved.version, older, savedAt: Date.now() }),
    'application/json',
  );
  return true;
}

async function save() {
  const values = { ...read(), id: id ?? newId };
  if (op === 'add-visit') values.restaurant = known(values.restaurant)?.id ?? values.restaurant;
  if (form.elements.remove_photo?.checked) values.remove_photo = 'on';
  const file = form.elements.photo?.files[0];
  let photo;
  if (file) {
    photo = { name: `${crypto.randomUUID()}.jpg`, bytes: await shrink(file) };
    values.photo = photo.name;
  }

  for (let attempt = 1; ; attempt++) {
    const { head, ...data } = await fetchData();
    const saved = await apply({ op, now: new Date().toISOString(), values, ...data, context });
    if (saved.error) throw new Error(saved.error);
    const additions = Object.entries(saved.files).map(([path, text]) => ({
      path,
      contents: toBase64(new TextEncoder().encode(text)),
    }));
    if (photo) additions.push({ path: `data/images/${photo.name}`, contents: toBase64(photo.bytes) });
    try {
      await github(
        `mutation ($input: CreateCommitOnBranchInput!) {
          createCommitOnBranch(input: $input) { commit { oid } }
        }`,
        {
          input: {
            branch: { repositoryNameWithOwner: context.repo, branchName: 'main' },
            message: { headline: saved.message },
            fileChanges: { additions, deletions: saved.deletions.map((path) => ({ path })) },
            expectedHeadOid: head,
          },
        },
      );
      return { saved, photo };
    } catch (error) {
      // Something else was saved in between. Apply the change to the newer data.
      if (error.type !== 'STALE_DATA' || attempt === 3) throw error;
    }
  }
}

let saving = false;
function showButton() {
  const button = form?.querySelector('button:not([type="button"])');
  if (!button) return;
  button.dataset.label ??= button.textContent;
  const ready = local || getKey();
  button.disabled = saving || !navigator.onLine || !ready;
  button.textContent = saving
    ? 'Saving…'
    : !navigator.onLine
      ? 'Go online to save'
      : ready
        ? button.dataset.label
        : 'Unlock editing to save';
}

async function submit() {
  if (saving) return;
  saving = true;
  showButton();
  say('');
  try {
    await saveDraft();
    const { saved, photo } = await save();
    // Saved for good from here on. Trouble below must not look like a failed save.
    const shown = await keepPreview(saved, photo).catch((error) => console.warn(error));
    await store('readwrite', (s) => s.delete(draftKey)).catch((error) => console.warn(error));
    if (shown || local) return location.assign(encodeURI(saved.url));
    say('Saved. It will be on the site in a minute or two.');
    form.classList.add('hidden');
  } catch (error) {
    console.warn(error);
    say(error.message);
    if (error instanceof KeyError) {
      localStorage.removeItem(KEY);
      document.getElementById('unlock')?.classList.remove('hidden');
    }
  }
  saving = false;
  showButton();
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

// ---- Cuisine picker: a searchable list with several choices, kept in a hidden field ----
const fold = (s) =>
  s.toLowerCase().normalize('NFD').replace(/\p{M}/gu, '').replace(/[^\p{L}\p{N}]+/gu, ' ').trim();

/** Every cuisine in the journal, alphabetically. */
const usedCuisines = () =>
  [...new Set(restaurants.flatMap((r) => r.cuisine))].sort((a, b) => a.localeCompare(b));

/** Returns a function that shows the hidden field's value again after it was filled in. */
function setUpCuisines() {
  const box = form.querySelector('[data-cuisines]');
  if (!box) return () => {};
  const field = form.elements.cuisine;
  const search = box.querySelector('[data-search]');
  const options = box.querySelector('[data-options]');
  const used = usedCuisines();
  const listed = JSON.parse(document.getElementById('cuisines').textContent);
  const isListed = (name) => listed.some(([, names]) => names.some((n) => fold(n) === fold(name)));
  const groups = [['Added by you', used.filter((n) => !isListed(n))], ...listed];
  // The journal's own spelling comes first.
  const all = [...used, ...groups.flatMap(([, names]) => names)];
  const chosen = () => field.value.split(',').map((c) => c.trim()).filter(Boolean);
  const isChosen = (name) => chosen().some((c) => fold(c) === fold(name));
  options.id = `${op}-cuisines`;
  search.setAttribute('aria-controls', options.id);
  let active = -1;

  function toggle(name) {
    const clean = name.replace(/[,\s]+/g, ' ').trim();
    if (!fold(clean)) return;
    const known = all.find((n) => fold(n) === fold(clean)) ?? clean;
    const rest = chosen().filter((c) => fold(c) !== fold(known));
    field.value = (isChosen(known) ? rest : [...rest, known]).join(', ');
    field.dispatchEvent(new Event('input', { bubbles: true })); // keeps the draft
    search.value = '';
    drawChosen();
  }

  function drawChosen() {
    search.setCustomValidity('');
    box.querySelector('[data-chosen]').replaceChildren(
      ...chosen().map((name) => {
        const button = document.createElement('button');
        button.type = 'button';
        button.className =
          'rounded-full bg-white py-2 pr-3 pl-4 text-sm font-medium text-black hover:bg-lemon focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-lemon';
        button.textContent = `${name} ×`;
        button.setAttribute('aria-label', `Remove ${name}`);
        button.addEventListener('click', () => {
          toggle(name);
          search.focus();
        });
        const row = document.createElement('li');
        row.append(button);
        return row;
      }),
    );
  }

  const rows = () => [...options.querySelectorAll('[role="option"]')];
  function highlight(index) {
    const list = rows();
    active = index === null || !list.length ? -1 : (index + list.length) % list.length;
    list.forEach((row, i) => row.classList.toggle('bg-edge', i === active));
    if (active < 0) return search.removeAttribute('aria-activedescendant');
    search.setAttribute('aria-activedescendant', list[active].id);
    list[active].scrollIntoView({ block: 'nearest' });
  }

  function open() {
    const text = fold(search.value);
    const scroll = options.scrollTop;
    let count = 0;
    const option = (name, label) => {
      const row = document.createElement('div');
      row.id = `${options.id}-${count++}`;
      row.role = 'option';
      row.ariaSelected = String(isChosen(name));
      row.dataset.name = name;
      row.className =
        "flex cursor-pointer justify-between px-3 py-2.5 hover:bg-edge aria-selected:text-lemon aria-selected:after:content-['✓']";
      row.textContent = label ?? name;
      return row;
    };
    // The ones in use are a shortcut at the top. A search lists each cuisine once, in its group.
    const drawn = (text ? groups : [['In the journal', used], ...groups]).flatMap(([group, names]) => {
      const found = names.filter((n) => ` ${fold(n)}`.includes(` ${text}`) || fold(group).startsWith(text));
      if (!found.length) return [];
      const part = document.createElement('div');
      part.role = 'group';
      part.ariaLabel = group;
      const heading = document.createElement('div');
      heading.ariaHidden = 'true';
      heading.className = 'sticky top-0 bg-raised px-3 pt-3 pb-1 text-sm text-dim';
      heading.textContent = group;
      part.append(heading, ...found.map((n) => option(n)));
      return [part];
    });
    const exact = all.find((n) => fold(n) === text);
    if (text && !exact && !isChosen(search.value))
      drawn.push(option(search.value, `Add “${search.value.trim()}”`));
    options.replaceChildren(...drawn);
    options.classList.remove('hidden');
    search.ariaExpanded = 'true';
    // Enter picks the exact match, else the first one. “Add” comes last.
    if (text) highlight(Math.max(0, rows().findIndex((r) => fold(r.dataset.name) === fold(exact ?? ''))));
    else {
      highlight(null);
      options.scrollTop = scroll;
    }
  }
  function close() {
    options.classList.add('hidden');
    search.ariaExpanded = 'false';
    search.removeAttribute('aria-activedescendant');
    active = -1;
  }

  search.addEventListener('focus', open);
  search.addEventListener('click', open);
  search.addEventListener('blur', () => {
    close();
    // Half-typed text would otherwise be lost without a word.
    search.setCustomValidity(search.value.trim() ? 'Pick or add this cuisine, or clear the box.' : '');
  });
  search.addEventListener('input', (event) => {
    event.stopPropagation(); // not part of the draft until picked
    search.setCustomValidity('');
    if (search.value.includes(',')) toggle(search.value);
    open();
  });
  search.addEventListener('keydown', (event) => {
    if (event.isComposing) return;
    const closed = options.classList.contains('hidden');
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      if (closed) open();
      const step = event.key === 'ArrowDown' ? 1 : -1;
      highlight(active < 0 ? (step > 0 ? 0 : -1) : active + step);
    } else if (event.key === 'Enter') {
      event.preventDefault();
      if (closed) return open();
      const name = rows()[active]?.dataset.name;
      if (name) {
        toggle(name);
        open();
      }
    } else if (event.key === 'Escape' && !closed) {
      event.preventDefault();
      close();
    } else if (event.key === 'Backspace' && !search.value && chosen().length) {
      toggle(chosen().at(-1));
      open();
    }
  });
  options.addEventListener('pointerdown', (event) => event.preventDefault()); // keep typing
  options.addEventListener('mousedown', (event) => event.preventDefault());
  options.addEventListener('click', (event) => {
    const name = event.target.closest('[role="option"]')?.dataset.name;
    if (!name) return;
    toggle(name);
    open();
  });
  drawChosen();
  return drawChosen;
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
  document.getElementById('title').textContent =
    { 'edit-visit': 'Edit ratings', 'edit-restaurant': 'Edit restaurant', 'rename-cuisine': 'Rename a cuisine', 'delete-record': 'Delete' }[op] ??
    'Add a review';
  const original = prepare();
  if (!original) {
    say(
      loadFailed
        ? 'The journal did not load. Check your connection and reload.'
        : 'That record does not exist. It may have been deleted.',
    );
    return showDrafts();
  }
  fill(original);
  form.classList.remove('hidden');
  for (const input of form.querySelectorAll('[type="date"]'))
    input.max = new Date().toLocaleDateString('en-CA');
  form.addEventListener('input', () => {
    clearTimeout(saveTimer);
    saveTimer = setTimeout(saveDraft, 400);
  });
  form.addEventListener('submit', (event) => {
    event.preventDefault();
    submit();
  });
  addEventListener('online', showButton);
  addEventListener('offline', showButton);
  setUpLock();
  showButton();
  const lookup = form.querySelector('[data-lookup]');
  if (lookup) setUpLookup(lookup);

  const drawCuisines = setUpCuisines();
  const draft = await store('readonly', (s) => s.get(draftKey));
  if (draft && op === 'edit-visit' && draft.values.version !== original.version) {
    say('The visit changed after you started this draft, so the current version is shown.');
  } else if (draft && !params.has('restaurant')) {
    fill(draft.values);
    newId = draft.newId ?? newId;
    say('Draft restored. It is not saved to the journal yet. Photos are not kept in drafts.');
  }
  drawCuisines();
  showNewPlace();
  await showDrafts();
}

start().catch((error) => {
  console.error(error);
  showNewPlace();
  say('Drafts are unavailable in this browser. You can still save.');
});
