<script lang="ts">
  import { onMount } from "svelte";
  import { call, type T } from "./model";
  let { t }: { t: T } = $props();
  let active = $state(false), pending = $state(true), failed = $state(false);
  async function change(enabled?: boolean) {
    pending = true;
    try {
      active = await call<boolean>("proxy", enabled === undefined ? {} : { enabled });
      failed = false;
    } catch {
      failed = true;
    } finally {
      pending = false;
    }
  }
  onMount(() => { void change(); });
</script>

<button type="button" class="wide" role="switch" aria-checked={active}
  disabled={pending} onclick={() => change(failed ? undefined : !active)}>
  TG WS Proxy · {pending ? "…" : failed ? t("Повторить", "Retry") :
    active ? t("Включён", "On") : t("Выключен", "Off")}
</button>
