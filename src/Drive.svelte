<script lang="ts">
  import Connection from "./Connection.svelte";
  import { onMount, tick } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import House from "@lucide/svelte/icons/house";
  import FolderClosed from "@lucide/svelte/icons/folder-closed";
  import Clock3 from "@lucide/svelte/icons/clock-3";
  import Star from "@lucide/svelte/icons/star";
  import ArrowDownUp from "@lucide/svelte/icons/arrow-down-up";
  import Settings2 from "@lucide/svelte/icons/settings-2";
  import CloudUpload from "@lucide/svelte/icons/cloud-upload";
  import FolderPlus from "@lucide/svelte/icons/folder-plus";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Search from "@lucide/svelte/icons/search";
  import LayoutGrid from "@lucide/svelte/icons/layout-grid";
  import List from "@lucide/svelte/icons/list";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import HardDrive from "@lucide/svelte/icons/hard-drive";
  import Download from "@lucide/svelte/icons/download";
  import Pencil from "@lucide/svelte/icons/pencil";
  import FolderInput from "@lucide/svelte/icons/folder-input";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Info from "@lucide/svelte/icons/info";
  import X from "@lucide/svelte/icons/x";
  import ArrowDown from "@lucide/svelte/icons/arrow-down";
  import ArrowUp from "@lucide/svelte/icons/arrow-up";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import Power from "@lucide/svelte/icons/power";
  import LogOut from "@lucide/svelte/icons/log-out";
  import Check from "@lucide/svelte/icons/check";
  import LockKeyhole from "@lucide/svelte/icons/lock-keyhole";
  import {
    size,
    call,
    filtered,
    pathTo,
    type Entry,
    type Job,
    type T,
    type Auth,
  } from "./model";
  import { previewCache } from "./previews";
  const load = previewCache();
  import Files from "./Files.svelte";
  import Transfers from "./Transfers.svelte";
  let {
    t,
    fail,
    update,
    profile,
    theme = $bindable(),
    lang = $bindable(),
    accent = $bindable(),
  }: {
    t: T;
    fail: (e: unknown) => void;
    update: (op: string) => Promise<void>;
    profile: NonNullable<Auth["profile"]>;
    theme: string;
    lang: string;
    accent: string;
  } = $props();
  let items = $state.raw<Entry[]>([]),
    jobs = $state.raw<Job[]>([]),
    selected = $state<string[]>([]),
    query = $state(""),
    dragging = $state(false),
    syncing = $state(false);
  let pointer: { id: number; x: number; y: number; item: Entry } | null = null;
  let holding = $state(false),
    hintX = $state(0),
    hintY = $state(0);
  let hover = $state<string | null>(null);
  let lastDrop = -1000;
  let highlight: HTMLElement | null = null;
  function target(x: number, y: number) {
    const node =
      document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-folder]") ??
      null;
    if (node !== highlight) {
      highlight?.classList.remove("drop-target");
      node?.classList.add("drop-target");
      highlight = node;
    }
    hover = node?.dataset.folder ?? null;
  }
  function resetPointer() {
    pointer = null;
    holding = false;
    dragging = false;
    highlight?.classList.remove("drop-target");
    highlight = null;
    hover = null;
  }
  function press(e: PointerEvent, item: Entry) {
    if (e.button !== 0 || !e.isPrimary || e.pointerType === "touch") return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    pointer = { id: e.pointerId, x: e.clientX, y: e.clientY, item };
  }
  function track(e: PointerEvent) {
    if (!pointer || e.pointerId !== pointer.id) return;
    if (!(e.buttons & 1)) {
      resetPointer();
      return;
    }
    if (!holding) {
      if (Math.hypot(e.clientX - pointer.x, e.clientY - pointer.y) < 6) return;
      if (!chosen.has(pointer.item.id)) selected = [pointer.item.id];
      holding = true;
      context = null;
    }
    hintX = Math.max(12, Math.min(innerWidth - 248, e.clientX + 16));
    hintY = Math.max(12, Math.min(innerHeight - 65, e.clientY + 16));
    target(e.clientX, e.clientY);
  }
  function release(e: PointerEvent) {
    if (!pointer || e.pointerId !== pointer.id) return;
    if (!holding) {
      resetPointer();
      return;
    }
    target(e.clientX, e.clientY);
    const folder = hover,
      ids = [...selected];
    const outside =
      e.clientX < 0 ||
      e.clientY < 0 ||
      e.clientX >= innerWidth ||
      e.clientY >= innerHeight;
    lastDrop = performance.now();
    resetPointer();
    if (outside) {
      const files = items
        .filter((i) => ids.includes(i.id) && !i.folder)
        .map((i) => i.id);
      if (files.length) void run("export_drop", { ids: files });
      else fail("FILE");
    } else if (folder !== null && !ids.includes(folder)) {
      void call("move", { ids, parent: folder })
        .then(() => {
          selected = [];
        })
        .catch(fail);
    }
  }
  let grid = $state(localStorage.grid !== "false"),
    limit = $state(Number(localStorage.limit) || 2);
  let history = $state([{ page: 0, parent: "" }]),
    pos = $state(0),
    place = $derived(history[pos]),
    page = $derived(place.page),
    parent = $derived(place.parent);
  let order = $state("date"),
    desc = $state(true),
    search: HTMLInputElement;
  let pages = $derived([
    t("Главная", "Home"),
    t("Мои файлы", "My files"),
    t("Недавние", "Recent"),
    t("Избранное", "Starred"),
    t("Передачи", "Transfers"),
    t("Настройки", "Settings"),
  ]);
  const icons = [House, FolderClosed, Clock3, Star, ArrowDownUp, Settings2];
  let path = $derived(pathTo(items, parent)),
    total = $derived(items.reduce((n, i) => n + i.size, 0));
  let rows = $derived(filtered(items, page, parent, query, order, desc));
  let first = $derived(items.find((i) => i.id === selected[0])),
    chosen = $derived(new Set(selected)),
    canSave = $derived(items.some((i) => chosen.has(i.id) && !i.folder));
  let dialog: HTMLDialogElement,
    modal = $state(""),
    name = $state(""),
    destination = $state(""),
    preview = $state(""),
    key = $state(""),
    working = $state(false);
  let context = $state<{ x: number; y: number } | null>(null);
  let labels = $derived<Record<string, string>>({
    upload: t("Загрузить", "Upload"),
    folder: t("Новая папка", "New folder"),
    rename: t("Переименовать", "Rename"),
    move: t("Переместить", "Move"),
    delete: t("Удалить", "Delete"),
    info: t("Сведения", "Details"),
    download: t("Скачать", "Download"),
    star: first?.favorite
      ? t("Убрать из избранного", "Unstar")
      : t("В избранное", "Star"),
    backup: t("Ключ восстановления", "Recovery key"),
    logout: t("Выйти из аккаунта", "Sign out"),
  });
  let actions = $derived(
    [
      { op: "download", icon: Download, show: canSave },
      { op: "star", icon: Star, show: true },
      { op: "rename", icon: Pencil, show: selected.length === 1 },
      { op: "move", icon: FolderInput, show: true },
      { op: "info", icon: Info, show: selected.length === 1 },
      { op: "delete", icon: Trash2, show: true },
    ].filter((a) => a.show),
  );
  async function refresh() {
    items = await call<Entry[]>("list");
    const ids = new Set(items.map((i) => i.id));
    selected = selected.filter((id) => ids.has(id));
    if (parent && !ids.has(parent)) go(1);
  }
  function run(op: string, args: object = {}) {
    return call(op, args).catch(fail);
  }
  async function sync() {
    syncing = true;
    try {
      await call("sync");
      await refresh();
    } catch (e) {
      fail(e);
    } finally {
      syncing = false;
    }
  }
  onMount(() => {
    const listeners = [
      listen("index", () => refresh().catch(fail)),
      listen<Job[]>("queue", (e) => (jobs = e.payload)),
      listen<Job>(
        "progress",
        (e) =>
          (jobs = jobs.map((j) => (j.id === e.payload.id ? e.payload : j))),
      ),
      listen<[number, number] | null>("dragging", ({ payload }) => {
        if (!payload) {
          resetPointer();
          return;
        }
        dragging = true;
        target(payload[0] / devicePixelRatio, payload[1] / devicePixelRatio);
      }),
      listen<[number, number]>("dropped", ({ payload }) => {
        target(payload[0] / devicePixelRatio, payload[1] / devicePixelRatio);
        const destination = hover ?? parent;
        resetPointer();
        run("upload", { parent: destination, drop: true });
      }),
    ];
    Promise.all(listeners)
      .then(async () => {
        await refresh();
        await run("limit", { count: limit });
        jobs = await call<Job[]>("queue");
      })
      .catch(fail);
    return () => listeners.forEach((l) => l.then((off) => off()));
  });
  function go(page: number, parent = "") {
    history.splice(pos + 1);
    history.push({ page, parent });
    step(1);
  }
  function step(by: number) {
    pos = Math.min(history.length - 1, Math.max(0, pos + by));
    selected = [];
    query = "";
    context = null;
    order = page === 1 ? "name" : "date";
    desc = page !== 1;
  }
  function select(e: MouseEvent, i: Entry) {
    if (performance.now() - lastDrop < 150) return;
    const id = i.id;
    if (e.shiftKey && selected.length) {
      const a = rows.findIndex((x) => x.id === selected[0]),
        b = rows.indexOf(i);
      selected = rows
        .slice(Math.min(a, b), Math.max(a, b) + 1)
        .map((x) => x.id);
    } else if (e.ctrlKey || e.metaKey)
      selected = chosen.has(id)
        ? selected.filter((x) => x !== id)
        : [...selected, id];
    else selected = [id];
  }
  function menu(e: MouseEvent, i: Entry) {
    e.preventDefault();
    e.stopPropagation();
    if (!chosen.has(i.id)) selected = [i.id];
    context = {
      x: Math.min(innerWidth - 248, e.clientX),
      y: Math.min(innerHeight - 310, e.clientY),
    };
  }
  function open(i: Entry) {
    if (i.folder) go(1, i.id);
    else {
      selected = [i.id];
      action("info", i);
    }
  }
  async function action(op: string, item = first) {
    context = null;
    if (op === "star") return run(op, { ids: selected, on: !item?.favorite });
    if (op === "download")
      return run(op, {
        ids: items
          .filter((i) => chosen.has(i.id) && !i.folder)
          .map((i) => i.id),
      });
    modal = op;
    name = op === "rename" ? item!.name : "";
    destination = "";
    preview = "";
    key = "";
    await tick();
    dialog.showModal();
    if (op === "backup")
      key = await call<string>("backup").catch((e) => {
        fail(e);
        return "";
      });
    if (
      op === "info" &&
      item &&
      /\.(jpe?g|png|webp)$/i.test(item.name) &&
      item.size <= 12 * 1024 ** 2
    )
      preview = await load(item.id).catch((e) => {
        fail(e);
        return "";
      });
  }
  async function confirm() {
    working = true;
    try {
      if (modal === "logout") await update("logout");
      else if (!["info", "backup"].includes(modal))
        await call(modal, {
          name,
          ids: selected,
          id: selected[0],
          parent: modal === "move" ? destination : parent,
        });
      if (modal === "folder" && page !== 1) go(1);
      dialog?.close();
    } catch (e) {
      dialog?.close();
      fail(e);
    } finally {
      working = false;
    }
  }
  function keys(e: KeyboardEvent) {
    if (e.key === "Escape") {
      resetPointer();
      if (!dialog.open) {
        selected = [];
        query = "";
        context = null;
      }
      return;
    }
    if (
      dialog.open ||
      e.target instanceof HTMLInputElement ||
      e.target instanceof HTMLSelectElement
    )
      return;
    if (e.altKey && e.key === "ArrowLeft") step(-1);
    else if (e.altKey && e.key === "ArrowRight") step(1);
    else if (e.ctrlKey && e.code === "KeyF") search.focus();
    else if (e.ctrlKey && e.code === "KeyA" && page < 4)
      selected = rows.map((i) => i.id);
    else if (e.ctrlKey && e.shiftKey && e.code === "KeyN") action("folder");
    else if (e.ctrlKey && e.code === "KeyU") run("upload", { parent });
    else if (e.key === "Delete" && first) action("delete");
    else if (e.key === "F2" && first) action("rename");
    else if (
      e.key === "Enter" &&
      first &&
      !(e.target instanceof HTMLButtonElement)
    )
      open(first);
    else return;
    e.preventDefault();
  }
</script>

<svelte:window
  onkeydown={keys}
  onpointermove={track}
  onpointerup={release}
  onpointercancel={resetPointer}
  onclick={() => (context = null)}
  onblur={() => (context = null)}
/>
<div class="shell">
  <aside>
    <div class="brand"><img src="/logo.svg" alt="" />LinkiDrive</div>
    <div class="create">
      <button class="primary" onclick={() => run("upload", { parent })}
        ><CloudUpload />{labels.upload}</button
      ><button
        class="primary"
        title={labels.folder}
        onclick={() => action("folder")}><FolderPlus /></button
      >
    </div>
    <nav>
      {#each pages.map( (label, i) => ({ label, Icon: icons[i] }) ) as { label, Icon }, i}<button
          aria-current={page === i ? "page" : undefined}
          class={{ active: page === i }}
          onclick={() => go(i)}
          ><Icon />{label}{#if i === 4 && jobs.length}<b>{jobs.length}</b
            >{/if}</button
        >{/each}
    </nav>
    <div class="usage">
      <HardDrive />
      <div>
        <strong>{size(total)}</strong><small
          >{t("Хранится в облаке", "Stored in cloud")}</small
        >
      </div>
    </div>
  </aside>
  <div class="workspace">
    <header>
      <button
        class="icon-button"
        title={t("Назад", "Back")}
        disabled={!pos}
        onclick={() => step(-1)}><ArrowLeft /></button
      >
      <button
        class="icon-button"
        title={t("Вперёд", "Forward")}
        disabled={pos === history.length - 1}
        onclick={() => step(1)}><ArrowRight /></button
      >
      <div class="search">
        <Search /><input
          placeholder={t("Поиск по файлам", "Search files")}
          bind:this={search}
          bind:value={query}
          oninput={() => {
            selected = [];
            if (page > 3) go(1);
          }}
        />{#if query}<button
            class="icon-button"
            aria-label={t("Очистить", "Clear")}
            onclick={() => (query = "")}><X /></button
          >{:else}<kbd>Ctrl F</kbd>{/if}
      </div>
      <button
        class="icon-button"
        title={t("Синхронизация", "Sync")}
        disabled={syncing}
        onclick={sync}><RefreshCw class={syncing ? "spin" : ""} /></button
      >
      <div class="group">
        <button
          title={t("Сетка", "Grid")}
          class={{ active: grid }}
          onclick={() => {
            grid = true;
            localStorage.grid = "true";
          }}><LayoutGrid /></button
        ><button
          title={t("Список", "List")}
          class={{ active: !grid }}
          onclick={() => {
            grid = false;
            localStorage.grid = "false";
          }}><List /></button
        >
      </div>
      <button title={profile.name} class="avatar" onclick={() => go(5)}
        >{profile.name[0]}</button
      >
    </header>
    <section class="surface">
      <div class="heading">
        <div class="crumbs">
          {#if query}<h1>{t("Результаты поиска", "Results")}</h1>
          {:else if parent}<button data-folder="" onclick={() => go(1)}
              >{pages[1]}</button
            >{#each path.slice(-3) as p}<ChevronRight /><button
                data-folder={p.id}
                onclick={() => go(1, p.id)}>{p.name}</button
              >{/each}
          {:else}<h1>{pages[page]}</h1>{/if}
        </div>
        {#if page < 4}
          <select aria-label={t("Сортировка", "Sort")} bind:value={order}
            ><option value="date">{t("По дате", "Date")}</option><option
              value="name">{t("По имени", "Name")}</option
            ><option value="size">{t("По размеру", "Size")}</option></select
          >
          <button
            class="icon-button"
            title={t("Порядок", "Order")}
            onclick={() => (desc = !desc)}
            >{#if desc}<ArrowDown />{:else}<ArrowUp />{/if}</button
          >
        {/if}
      </div>
      {#if page === 5}
        <div class="settings enter">
          <h2>{profile.name} {profile.premium ? " · Telegram Premium" : ""}</h2>
          <label
            >{t("Язык", "Language")}<select bind:value={lang}
              ><option value="ru">Русский</option><option value="en"
                >English</option
              ></select
            ></label
          >
          <div>
            {t("Тема", "Theme")}
            <div class="group">
              {#each ["light", "dark", "amoled"] as mode, i}<button
                  class={{ active: theme === mode }}
                  onclick={() => (theme = mode)}
                  >{[t("Светлая", "Light"), t("Тёмная", "Dark"), "AMOLED"][
                    i
                  ]}</button
                >{/each}
            </div>
          </div>
          <label
            >{t("Цвет акцента", "Accent")}<input
              type="color"
              bind:value={accent}
            /></label
          >
          <label
            >{t("Параллельные передачи", "Parallel transfers")} · {limit}<input
              type="range"
              min="1"
              max="6"
              bind:value={limit}
              onchange={() => {
                localStorage.limit = String(limit);
                run("limit", { count: limit });
              }}
            /></label
          >
          <Connection {t} />
          <p>
            {t(
              "Вложения из канала автоматически копируются в «Мои файлы». Оригинал в Telegram остаётся без шифрования LinkiDrive.",
              "Channel attachments are copied to My files. The Telegram original remains outside LinkiDrive encryption.",
            )}
          </p>
          <button onclick={() => action("backup")}
            ><KeyRound />{labels.backup}</button
          >
          <button onclick={() => action("logout")}
            ><LogOut />{labels.logout}</button
          >
          <button onclick={() => run("quit")}
            ><Power />{t("Закрыть LinkiDrive", "Quit LinkiDrive")}
            <kbd>Ctrl Q</kbd></button
          >
          <p>LinkiDrive · LinkiApps 0.1.0</p>
          <p>
            {t(
              "Telegram не гарантирует бессрочную сохранность данных. Храните резервные копии.",
              "Telegram does not guarantee permanent storage. Keep backups.",
            )}
          </p>
        </div>
      {:else if page === 4}<Transfers {jobs} {t} {run} />
      {:else}
        {#if page === 0 && !query && items.length}
          <div class="quick">
            <button class="tonal" onclick={() => go(1)}
              ><FolderClosed />{pages[1]}<ChevronRight /></button
            ><button class="tonal" onclick={() => go(3)}
              ><Star />{pages[3]}<ChevronRight /></button
            >
          </div>
          <h3>{pages[2]}</h3>
        {/if}
        {#key place.page + parent + query + order + desc + grid}
          <Files
            {load}
            {rows}
            {grid}
            {chosen}
            {press}
            {select}
            {menu}
            {open}
            {t}
            {page}
            {query}
            {lang}
            clear={() => (selected = [])}
          />
        {/key}
        {#if selected.length}
          <div class="float">
            <button
              title={t("Снять выделение", "Deselect")}
              onclick={() => (selected = [])}><X /></button
            >{selected.length}{#each actions as a}<button
                title={labels[a.op]}
                onclick={() => action(a.op)}><a.icon /></button
              >{/each}
          </div>
        {:else if jobs.length}<button class="float mini" onclick={() => go(4)}
            ><ArrowDownUp />{pages[4]} · {jobs.length}
            <span>{size(jobs.reduce((sum, j) => sum + j.speed, 0))}/s</span
            ></button
          >{/if}
      {/if}
    </section>
  </div>
</div>
{#if context}<div
    class="context"
    style:left={context.x + "px"}
    style:top={context.y + "px"}
  >
    {#each actions as a}<button onclick={() => action(a.op)}
        ><a.icon />{labels[a.op]}</button
      >{/each}
  </div>{/if}
{#if dragging}<div class="drop">
    <CloudUpload size={22} />{t("Загрузить в", "Upload to")} · {items.find(
      (i) => i.id === (hover ?? parent),
    )?.name || pages[1]}
  </div>{/if}
{#if holding}
  <div class="drag-hint" style:left={hintX + "px"} style:top={hintY + "px"}>
    {selected.length} · {hover !== null
      ? items.find((i) => i.id === hover)?.name || pages[1]
      : t("В папку или на рабочий стол", "To folder or desktop")}
  </div>
{/if}
<dialog
  bind:this={dialog}
  onclose={() => {
    key = "";
    preview = "";
    modal = "";
  }}
>
  <form
    onsubmit={(e) => {
      e.preventDefault();
      confirm();
    }}
  >
    <h2>{labels[modal]}</h2>
    {#if modal === "folder" || modal === "rename"}<label class="field"
        >{t("Имя", "Name")}<input required bind:value={name} /></label
      >
    {:else if modal === "move"}<select bind:value={destination}
        ><option value="">{pages[1]}</option
        >{#each items.filter((i) => i.folder && !chosen.has(i.id)) as i}<option
            value={i.id}
            >{pathTo(items, i.id)
              .map((a) => a.name)
              .join(" / ")}</option
          >{/each}</select
      >
    {:else if modal === "delete"}<p>
        {t(
          "Удалить выбранные объекты и всё их содержимое без возможности отмены?",
          "Permanently delete the selected items and their contents?",
        )} ({selected.length})
      </p>
    {:else if modal === "logout"}<p>
        {t(
          "Перед выходом сохраните ключ восстановления.",
          "Save your recovery key before signing out.",
        )}
      </p>
    {:else if modal === "backup"}<textarea readonly value={key}></textarea>
    {:else if modal === "info" && first}
      {#if preview}<img class="preview" src={preview} alt={first.name} />{/if}
      <strong>{first.name}</strong>
      <p>
        {pathTo(items, first.parent)
          .map((i) => i.name)
          .join(" / ") || pages[1]}
      </p>
      <p>
        {size(first.size)} · {new Date(first.date * 1000).toLocaleString(lang)}
      </p>
      <small
        ><LockKeyhole />AES-256-GCM · {first.parts}
        {t("частей", "parts")}</small
      >
    {/if}
    <div class="buttons">
      {#if !["info", "backup"].includes(modal)}<button
          type="button"
          onclick={() => dialog.close()}>{t("Отмена", "Cancel")}</button
        >{/if}<button disabled={working} class="primary" type="submit"
        ><Check />{["info", "backup"].includes(modal)
          ? "OK"
          : labels[modal]}</button
      >
    </div>
  </form>
</dialog>
