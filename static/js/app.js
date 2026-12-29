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

if ('serviceWorker' in navigator) {
  navigator.serviceWorker
    .register(`${base}/sw.js`, { scope: `${base}/` })
    .catch((error) => console.warn('Offline reading is unavailable:', error));
}
