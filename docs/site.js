// The gallery falls back to ordinary image links without JavaScript.
const controls = document.querySelector(".gallery-controls");
const views = [...controls.querySelectorAll("[aria-controls]")];
const poses = [...document.querySelectorAll('input[name="pose"]')];
const dialog = document.querySelector("dialog");
const initial = new URLSearchParams(location.search);

function remember(name, value, fallback) {
  if (location.protocol === "file:") return;
  const url = new URL(location.href);
  if (value === fallback) url.searchParams.delete(name);
  else url.searchParams.set(name, value);
  history.replaceState(null, "", url);
}

function selectView(selected) {
  for (const button of views) {
    const active = button === selected;
    const shot = document.getElementById(button.getAttribute("aria-controls"));
    button.setAttribute("aria-pressed", String(active));
    shot.hidden = !active;
    if (active) {
      document.getElementById("screen-description").textContent = shot.querySelector("img").alt;
    }
  }
}

for (const button of views) {
  button.addEventListener("click", () => {
    selectView(button);
    remember("view", button.value, views[0].value);
  });
}
for (const pose of poses) {
  pose.addEventListener("change", () => remember("pose", pose.value, poses[0].value));
}

selectView(views.find(button => button.value === initial.get("view")) ?? views[0]);
(poses.find(pose => pose.value === initial.get("pose")) ?? poses[0]).checked = true;
controls.hidden = false;
controls.querySelector(".expand").addEventListener("click", () => {
  document.querySelector(".screens .shot:not([hidden])")?.click();
});

if (typeof dialog.showModal === "function") {
  for (const link of document.querySelectorAll(".shot")) {
    link.addEventListener("click", (event) => {
      if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
      event.preventDefault();
      const image = link.querySelector("img").cloneNode();
      image.loading = "eager";
      dialog.querySelector(".zoomed").replaceChildren(image);
      dialog.querySelector("#full-size").href = link.href;
      dialog.showModal();
      dialog.querySelector("button").focus();
    });
  }
}
