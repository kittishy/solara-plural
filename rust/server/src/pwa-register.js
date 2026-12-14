function dismissPrivatePreviews() {
  for (const preview of document.querySelectorAll("details.private-preview[open]")) {
    preview.open = false;
  }
}
document.addEventListener("visibilitychange", () => {
  if (document.hidden) dismissPrivatePreviews();
});
window.addEventListener("pagehide", dismissPrivatePreviews);

if ("serviceWorker" in navigator) {
  navigator.serviceWorker.register("/service-worker.js").catch(() => {});
}
