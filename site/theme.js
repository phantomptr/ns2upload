// Light or dark: the visitor's system, or what the header's button chose. Runs before the page is drawn.
"use strict";
{
  const key = "ns2upload.site.theme";
  const root = document.documentElement;
  const system = matchMedia("(prefers-color-scheme: dark)");
  const saved = () => { try { return localStorage.getItem(key); } catch { return null; } };
  const isDark = () => (root.dataset.theme ? root.dataset.theme === "dark" : system.matches);
  // The pictures of the app follow the page.
  const pictures = () => document.querySelectorAll("img[data-shot]").forEach((img) => {
    const src = `assets/shots/${img.dataset.shot}-${isDark() ? "dark" : "light"}.webp`;
    if (img.getAttribute("src") !== src) img.src = src;
  });
  const theme = saved();
  if (theme === "light" || theme === "dark") root.dataset.theme = theme;
  system.addEventListener("change", pictures);
  document.addEventListener("DOMContentLoaded", () => {
    pictures();
    document.getElementById("theme").addEventListener("click", () => {
      root.dataset.theme = isDark() ? "light" : "dark";
      try { localStorage.setItem(key, root.dataset.theme); } catch { /* a private window: for this visit */ }
      pictures();
    });
  });
}
