<script lang="ts">
  import Thumbnail from "./Thumbnail.svelte";
  import Folder from "@lucide/svelte/icons/folder";
  import FileText from "@lucide/svelte/icons/file-text";
  import FileImage from "@lucide/svelte/icons/file-image";
  import FileMusic from "@lucide/svelte/icons/file-music";
  import FileVideo from "@lucide/svelte/icons/file-video";
  import Archive from "@lucide/svelte/icons/archive";
  import Star from "@lucide/svelte/icons/star";
  import EllipsisVertical from "@lucide/svelte/icons/ellipsis-vertical";
  import SearchX from "@lucide/svelte/icons/search-x";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import Clock3 from "@lucide/svelte/icons/clock-3";
  import { size, type Entry, type T } from "./model";
  let {
    load,
    rows,
    grid,
    chosen,
    select,
    press,
    open,
    menu,
    clear,
    t,
    page,
    query,
    lang,
  }: {
    load: (id: string, visible: () => boolean) => Promise<string>;
    rows: Entry[];
    grid: boolean;
    chosen: Set<string>;
    press: (e: PointerEvent, i: Entry) => void;
    select: (e: MouseEvent, i: Entry) => void;
    open: (i: Entry) => void;
    menu: (e: MouseEvent, i: Entry) => void;
    clear: () => void;
    t: T;
    page: number;
    query: string;
    lang: string;
  } = $props();
  let width = $state(700),
    height = $state(550),
    top = $state(0);
  let cols = $derived(grid ? Math.max(1, Math.floor(width / 175)) : 1),
    rh = $derived(grid ? 150 : 56);
  let start = $derived(Math.max(0, Math.floor(top / rh) - 2) * cols);
  let visible = $derived(
    rows.slice(start, start + (Math.ceil(height / rh) + 5) * cols),
  );
  function glyph(i: Entry) {
    if (i.folder) return Folder;
    const ext = i.name.toLowerCase().split(".").pop() || "";
    if (/^(jpg|jpeg|webp|png|gif)$/.test(ext)) return FileImage;
    if (/^(mp3|wav|flac)$/.test(ext)) return FileMusic;
    if (/^(mp4|mkv|avi|mov)$/.test(ext)) return FileVideo;
    if (/^(zip|rar|7z|gz)$/.test(ext)) return Archive;
    return FileText;
  }
  let Empty = $derived(
    query ? SearchX : page === 3 ? Star : page === 2 ? Clock3 : FolderOpen,
  );
</script>

{#if !rows.length}
  <div class="empty enter">
    <div class="symbol"><Empty size={42} /></div>
    <h2>
      {query
        ? t("Ничего не найдено", "No results")
        : page === 3
          ? t("Нет избранных файлов", "No starred files")
          : page === 2 || page === 0
            ? t("Нет недавних файлов", "No recent files")
            : t("В папке пока пусто", "This folder is empty")}
    </h2>
    <p>
      {query
        ? t("Попробуйте другое имя файла.", "Try another file name.")
        : page === 3
          ? t(
              "Выберите файл и нажмите на звезду.",
              "Select a file and click the star.",
            )
          : t(
              "Перетащите файлы сюда или нажмите «Загрузить».",
              "Drag files here or choose Upload.",
            )}
    </p>
  </div>
{:else}
  <div
    class="scroll enter"
    role="group"
    bind:clientWidth={width}
    bind:clientHeight={height}
    onscroll={(e) => (top = e.currentTarget.scrollTop)}
    onpointerdown={(e) => {
      if (!(e.target as HTMLElement).closest("button")) clear();
    }}
  >
    <div
      style:height={Math.ceil(rows.length / cols) * rh + 80 + "px"}
      style:padding-top={Math.floor(start / cols) * rh + "px"}
    >
      <div
        class={["entries", { grid }]}
        style:grid-template-columns={"repeat(" + cols + ",minmax(0,1fr))"}
      >
        {#each visible.map( (i) => ({ i, Icon: glyph(i) }) ) as { i, Icon } (i.id)}
          <div
            data-folder={i.folder ? i.id : undefined}
            class={["entry", { marked: chosen.has(i.id) }]}
          >
            <button
              class="file"
              title={i.name}
              onpointerdown={(e) => press(e, i)}
              ondragstart={(e) => e.preventDefault()}
              onclick={(e) => select(e, i)}
              ondblclick={() => open(i)}
              onkeydown={(e) => {
                if (e.key === "Enter") open(i);
              }}
              oncontextmenu={(e) => menu(e, i)}
            >
              {#if grid && !i.folder && i.size > 0 && i.size <= 2 * 1024 ** 2 && /\.(jpe?g|png|webp)$/i.test(i.name)}
                <Thumbnail id={i.id} {load} />
              {:else}
                <Icon
                  size={grid ? 44 : 24}
                  fill={i.folder ? "currentColor" : "none"}
                />
              {/if}
              <span>{i.name}</span>{#if i.favorite}<Star
                  class="star"
                  fill="currentColor"
                  size={16}
                />{/if}
              {#if !grid}<small
                  >{new Date(i.date * 1000).toLocaleDateString(lang)}</small
                >{/if}<small
                >{i.folder ? t("Папка", "Folder") : size(i.size)}</small
              >
            </button>
            <button
              class="dots"
              title={t("Действия", "Actions")}
              onclick={(e) => menu(e, i)}><EllipsisVertical size={18} /></button
            >
          </div>
        {/each}
      </div>
    </div>
  </div>
{/if}
