const startup = document.getElementById("bartender-startup");
const message = document.getElementById("bartender-startup-message");
const reload = document.getElementById("bartender-reload");

function showRetry(text) {
  message.textContent = text;
  reload.hidden = false;
}

const slowStartup = setTimeout(() => {
  showRetry("Bartender is taking longer than usual to load.");
}, 20_000);

try {
  const { default: init } = await import("./pkg/bartender.js");
  await init();
  // Fission reports presented content frames. The canvas exists before it paints.
  const firstFrame = setInterval(() => {
    if (window.__FISSION_RENDERED_FRAME_COUNT > 0) {
      clearInterval(firstFrame);
      clearTimeout(slowStartup);
      startup.remove();
    }
  }, 100);
} catch (error) {
  clearTimeout(slowStartup);
  showRetry("Bartender couldn't start. Reload the page to try again.");
  console.error("Bartender startup failed", error);
}
