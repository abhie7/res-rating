// Runs on every page: offline support and the offline notice.
const { base } = document.querySelector('script[data-base]').dataset;
const notice = document.getElementById('offline');

function showStatus() {
  notice.textContent = navigator.onLine ? '' : 'You are offline. Showing the saved copy.';
  notice.classList.toggle('hidden', navigator.onLine);
}
addEventListener('online', showStatus);
addEventListener('offline', showStatus);
showStatus();

if ('serviceWorker' in navigator) {
  navigator.serviceWorker
    .register(`${base}/sw.js`, { scope: `${base}/` })
    .catch((error) => console.warn('Offline reading is unavailable:', error));
}
