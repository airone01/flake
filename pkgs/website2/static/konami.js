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
    popup.showPopover();
    keyHistory = [];
  }
});
