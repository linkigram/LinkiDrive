import "@fontsource-variable/roboto/index.css";

import "./style.css";
import { mount } from "svelte";
import App from "./App.svelte";
import { call } from "./model";
try {
  mount(App, { target: document.getElementById("app")! });
  document.getElementById("boot")?.remove();
  void call("mounted");
} catch {
  const boot = document.getElementById("boot");
  if (boot)
    boot.textContent =
      "LinkiDrive · Ошибка загрузки интерфейса / Interface failed to load";
  void call("failed");
}
