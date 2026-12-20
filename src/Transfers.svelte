<script lang="ts">
  import ArrowUpFromLine from "@lucide/svelte/icons/arrow-up-from-line";
  import ArrowDownToLine from "@lucide/svelte/icons/arrow-down-to-line";
  import ArrowDownUp from "@lucide/svelte/icons/arrow-down-up";
  import Pause from "@lucide/svelte/icons/pause";
  import Play from "@lucide/svelte/icons/play";
  import X from "@lucide/svelte/icons/x";
  import { size, explain, type Job, type T } from "./model";
  let {
    jobs,
    t,
    run,
  }: { jobs: Job[]; t: T; run: (op: string, args: object) => void } = $props();
  let status = $derived<Record<string, string>>({
    active: t("В процессе", "Active"),
    paused: t("Пауза", "Paused"),
    failed: t("Ошибка", "Failed"),
    waiting: t("Ожидание повтора", "Retry pending"),
    queued: t("В очереди", "Queued"),
    committing: t("Завершение", "Finishing"),
    cancelled: t("Отмена", "Cancelling"),
  });
  let percent = $derived(
    Math.floor(
      (100 * jobs.reduce((a, j) => a + j.done, 0)) /
        Math.max(
          1,
          jobs.reduce((a, j) => a + j.size, 0),
        ),
    ),
  );
</script>

{#if !jobs.length}<div class="empty enter">
    <div class="symbol"><ArrowDownUp size={40} /></div>
    <h2>{t("Нет активных передач", "No active transfers")}</h2>
    <p>
      {t(
        "Здесь появятся загрузки и скачивания.",
        "Uploads and downloads will appear here.",
      )}
    </p>
  </div>
{:else}
  <div class="scroll enter">
    <h3>{t("Общий прогресс", "Overall progress")} · {percent}%</h3>
    {#each jobs.map( (j) => ({ j, resume: ["failed", "paused", "waiting"].includes(j.status) }) ) as { j, resume } (j.id)}
      <div class="job">
        {#if j.upload}<ArrowUpFromLine />{:else}<ArrowDownToLine />{/if}
        <div>
          <strong>{j.name}</strong>
          <div class="track">
            <div
              class={["wave", { moving: j.status === "active" }]}
              style:width={Math.min(100, (j.done / Math.max(1, j.size)) * 100) +
                "%"}
            ></div>
          </div>
          <small
            >{status[j.status]} · {size(j.done)} / {size(j.size)}
            {j.speed
              ? " · " +
                size(j.speed) +
                "/s · " +
                Math.ceil((j.size - j.done) / j.speed) +
                " s"
              : ""}
            {#if j.error === "MTPROTO_CLUSTER_INVALID" && j.status === "waiting"}
              {t("Переподключение к Telegram…", "Reconnecting to Telegram…")}
            {:else}
              {explain(t, j.error)}
            {/if}</small
          >
        </div>
        {#if !["committing", "cancelled"].includes(j.status)}
          <button
            title={resume ? t("Продолжить", "Resume") : t("Пауза", "Pause")}
            onclick={() =>
              run("control", { id: j.id, action: resume ? "resume" : "pause" })}
            >{#if resume}<Play />{:else}<Pause />{/if}</button
          >
          <button
            title={t("Отмена", "Cancel")}
            onclick={() => run("control", { id: j.id, action: "cancel" })}
            ><X /></button
          >
        {/if}
      </div>
    {/each}
  </div>
{/if}
