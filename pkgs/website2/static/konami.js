const konamiCode = [
  "ArrowUp",
  "ArrowUp",
  "ArrowDown",
  "ArrowDown",
  "ArrowLeft",
  "ArrowRight",
  "ArrowLeft",
  "ArrowRight",
  "b",
  "a",
];

let keyHistory = [];
const popup = document.getElementById("secret-popup");
const link = document.getElementById("secret-link");
const siteName = document.getElementById("secret-site");
// [{name, url}, ...] from data/sites.toml, embedded by base.html
const sites = JSON.parse(document.getElementById("sites").textContent);

// Points the popup at a new random site each time the code is entered
function pickSite() {
  if (sites.length === 0) return;
  const site = sites[Math.floor(Math.random() * sites.length)];
  link.href = site.url;
  siteName.textContent = `: ${site.name}`;
}

document.addEventListener("keydown", (e) => {
  const tag = e.target.tagName;
  if (tag === "INPUT" || tag === "TEXTAREA" || e.target.isContentEditable)
    return;

  const key = e.key.length === 1 ? e.key.toLowerCase() : e.key;
  if (!konamiCode.includes(key)) {
    keyHistory = [];
    return;
  }

  keyHistory.push(key);
  if (keyHistory.length > konamiCode.length) keyHistory.shift();

  const isMatch =
    keyHistory.length === konamiCode.length &&
    keyHistory.every((v, i) => v === konamiCode[i]);

  if (isMatch) {
    pickSite();
    popup.showPopover();
    keyHistory = [];
  }
});
