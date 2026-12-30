// The static page retains Browse, all instructions and the direct signed APK link.
const previews = {
  home: ["Browse", "Upper display with the Browse preview and smiling bag",
    "Lower display showing the Browse carousel and search bar"],
  options: ["Settings", "Upper display with the Settings preview and tools",
    "Lower display with Settings and Other selected"]
};
const modes = document.querySelector(".modes");
const caption = document.querySelector("#demo-caption");
const buttons = [...modes.querySelectorAll("button")];
const upper = document.querySelector("#upper");
const lower = document.querySelector("#lower");
for (const button of buttons) {
  button.addEventListener("click", () => {
    const mode = button.dataset.mode;
    const [label, topAlt, bottomAlt] = previews[mode];
    upper.src = "Hero-1920-" + mode + ".webp";
    lower.src = "Controls-1240-" + mode + ".webp";
    upper.alt = topAlt;
    lower.alt = bottomAlt;
    for (const option of buttons) option.setAttribute("aria-pressed", String(option === button));
    caption.textContent = label + " preview";
  });
}
caption.classList.add("sr-only");
modes.hidden = false;
