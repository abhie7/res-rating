// Runs on every page: offline support, owner links, and pages saved but not yet published.
const script = document.querySelector('script[data-base]').dataset;
const { base } = script;
const notice = document.getElementById('notice');

// ---- Owner links. These only open forms. GitHub decides who may save. ----
let unlocked = 'local' in script;
try {
  unlocked ||= localStorage.getItem('food-journal-key') !== null;
} catch {
  // Storage is blocked, so this browser can't be the owner's.
}
for (const link of document.querySelectorAll('[data-owner]')) link.hidden = !unlocked;

// ---- Saved pages waiting to be published (written by edit.js, served by sw.js) ----
const PREVIEW = 'preview-food-journal';
let waiting = '';

async function checkPreview() {
  if (!('caches' in window) || !(await caches.has(PREVIEW))) return;
  const cache = await caches.open(PREVIEW);
  const state = await (await cache.match(`${base}/preview.json`))?.json();
  let live;
  try {
    live = await (await fetch(`${base}/version.json`, { cache: 'no-store' })).json();
  } catch {
    // Offline or mid-publish. Keep the preview and look again below.
  }
  // Done once our version is live, or a version we have never seen replaced it.
  if (!state || live === state.version || (live && !state.older.includes(live))) {
    await caches.delete(PREVIEW);
    waiting = '';
  } else {
    waiting =
      Date.now() - state.savedAt < 10 * 60_000
        ? 'Saved. Other people will see it in a minute or two.'
        : 'Saved on GitHub, but not published yet. Check the Actions tab on GitHub.';
    setTimeout(checkPreview, 10_000);
  }
  showNotice();
}

function showNotice() {
  notice.textContent = navigator.onLine ? waiting : 'You are offline. Showing the saved copy.';
  notice.classList.toggle('hidden', !notice.textContent);
}
addEventListener('online', showNotice);
addEventListener('offline', showNotice);
showNotice();
checkPreview();

// ---- Photos that change by themselves ----
// Costs nothing off screen: only visible cards run, and each photo loads when its turn comes.
const EVERY = 3000; // plus the fade
const STILL = 'food-journal-still';
const calm = matchMedia('(prefers-reduced-motion: reduce)');
let paused = false;
try {
  paused = localStorage.getItem(STILL) !== null;
} catch {
  // Storage is blocked, so the choice lasts for this page only.
}

function carousel(box) {
  const slides = [...box.querySelectorAll('[data-slide]')];
  const marks = [...box.querySelectorAll('[data-mark]')];
  const card = box.closest('a') ?? box;
  let at = 0;
  let timer;
  let visible = false;
  let held = false;
  let busy = false;

  async function show(next) {
    if (busy || next === at) return;
    busy = true;
    const from = slides[at];
    const to = slides[next];
    try {
      if (to.dataset.src && !to.naturalWidth) to.src = to.dataset.src;
      await to.decode(); // so the fade never waits for pixels
      to.hidden = false;
      to.classList.add('z-1');
      marks.forEach((mark, i) => mark.toggleAttribute('data-on', i === next));
      const frames = [{ opacity: 0, transform: 'scale(1.04)' }, { opacity: 1, transform: 'none' }];
      await to.animate(frames, { duration: calm.matches ? 0 : 1100, easing: 'cubic-bezier(.4, 0, .2, 1)' }).finished;
      from.hidden = true;
      to.classList.remove('z-1');
      at = next;
    } catch {
      // Offline and not seen before. Keep the current photo and try again next time.
    }
    busy = false;
  }
  function run(delay = EVERY) {
    clearTimeout(timer);
    if (!visible || held || paused || calm.matches || document.hidden) return;
    timer = setTimeout(async () => {
      await show((at + 1) % slides.length);
      run();
    }, delay);
  }
  async function turn(next) {
    clearTimeout(timer);
    await show((next + slides.length) % slides.length);
    run();
  }

  const hold = (value) => () => {
    held = value;
    run();
  };
  card.addEventListener('pointerenter', (e) => e.pointerType === 'mouse' && hold(true)());
  card.addEventListener('pointerleave', (e) => e.pointerType === 'mouse' && hold(false)());
  marks.forEach((mark, i) => mark.addEventListener('click', () => mark.matches('button') && turn(i)));
  let start;
  box.addEventListener('touchstart', (e) => (start = e.changedTouches[0]), { passive: true });
  box.addEventListener('touchend', (e) => {
    const { clientX, clientY } = e.changedTouches[0];
    const dx = clientX - start.clientX;
    if (Math.abs(dx) < 40 || Math.abs(dx) < 1.5 * Math.abs(clientY - start.clientY)) return;
    if (e.cancelable) e.preventDefault(); // a swipe is not a tap on the card
    turn(at + (dx < 0 ? 1 : -1));
  });
  new IntersectionObserver(([entry]) => {
    if (entry.isIntersecting === visible) return;
    visible = entry.isIntersecting;
    run(EVERY + Math.random() * 2000); // neighbours should not change together
  }, { threshold: 0.4 }).observe(box);
  return run;
}

const carousels = [...document.querySelectorAll('[data-carousel]')].map(carousel);
if (carousels.length) {
  const again = () => carousels.forEach((run) => run());
  document.addEventListener('visibilitychange', again);
  calm.addEventListener('change', again);
  const button = document.querySelector('[data-pause]');
  const label = () => (button.textContent = paused ? 'Play photos' : 'Pause photos');
  button.hidden = false;
  label();
  button.addEventListener('click', () => {
    paused = !paused;
    try {
      if (paused) localStorage.setItem(STILL, '1');
      else localStorage.removeItem(STILL);
    } catch {
      // See above.
    }
    label();
    again();
  });
}

if ('serviceWorker' in navigator) {
  navigator.serviceWorker
    .register(`${base}/sw.js`, { scope: `${base}/` })
    .catch((error) => console.warn('Offline reading is unavailable:', error));
}
