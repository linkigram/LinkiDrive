<script lang="ts">
  import { onMount, tick } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { call, palette, explain, type Auth } from "./model";
  import Login from "./Login.svelte";
  import Drive from "./Drive.svelte";
  import X from "@lucide/svelte/icons/x";
  let lang = $state(localStorage.lang || "ru"),
    theme = $state(localStorage.theme || "light"),
    accent = $state(localStorage.accent || "#465ade");
  let auth = $state<Auth>({ stage: "starting" }),
    error = $state(""),
    busy = $state(false);
  let t = $derived(
    lang === "ru" ? (r: string, _e: string) => r : (_r: string, e: string) => e,
  );
  $effect(() => {
    palette(accent, theme);
    localStorage.theme = theme;
    localStorage.accent = accent;
  });
  $effect(() => {
    document.documentElement.lang = lang;
    localStorage.lang = lang;
  });
  let pending = false;
  function fail(e: unknown) {
    error = String(e);
  }
  async function update(op = "state", args: object = {}) {
    if (busy) {
      pending = true;
      return;
    }
    busy = true;
    error = "";
    try {
      const result = await call<Auth>(op, args);
      if (result) {
        auth = result;
        if (result.stage !== "starting") {
          await tick();
          const root = document.querySelector<HTMLElement>(
            ".login h1, .shell .brand",
          );
          if (
            root?.innerText.trim() &&
            root.offsetWidth > 0 &&
            root.offsetHeight > 0
          )
            void call("rendered", { stage: result.stage });
        }
      }
    } catch (e) {
      fail(e);
      if (auth.stage === "starting") auth = { stage: "error" };
    } finally {
      busy = false;
      if (pending) {
        pending = false;
        if (auth.stage !== "backup") void update();
      }
    }
  }
  onMount(() => {
    const listeners = [
      listen("auth", () => update()),
      listen<string>("warning", (e) => fail(e.payload)),
    ];
    Promise.all(listeners)
      .then(() => update())
      .catch((e) => {
        fail(e);
        auth = { stage: "error" };
      });
    return () => listeners.forEach((l) => l.then((off) => off()));
  });
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.ctrlKey && e.code === "KeyQ") {
      e.preventDefault();
      if (!e.repeat) void call("quit").catch(fail);
    }
  }}
/>
{#if auth.stage === "ready"}
  <Drive
    {t}
    {fail}
    {update}
    profile={auth.profile!}
    bind:theme
    bind:accent
    bind:lang
  />
{:else}
  <Login {auth} {t} {update} {busy} bind:lang />
{/if}
{#if error}<div class="snack" role="alert">
    {explain(t, error)}<button
      aria-label={t("Закрыть", "Close")}
      onclick={() => (error = "")}><X /></button
    >
  </div>{/if}
