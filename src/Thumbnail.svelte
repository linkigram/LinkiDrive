<script lang="ts">
  import { onMount } from "svelte";
  import FileImage from "@lucide/svelte/icons/file-image";
  let {
    id,
    load,
  }: {
    id: string;
    load: (id: string, visible: () => boolean) => Promise<string>;
  } = $props();
  let node: HTMLSpanElement;
  let url = $state("");
  onMount(() => {
    let active = true;
    const observer = new IntersectionObserver(([entry]) => {
      if (!entry.isIntersecting) return;
      observer.disconnect();
      load(id, () => active)
        .then((src) => {
          if (active) url = src;
        })
        .catch(() => {});
    });
    observer.observe(node);
    return () => {
      active = false;
      observer.disconnect();
    };
  });
</script>

<span class="thumb" bind:this={node}
  >{#if url}<img alt="" src={url} />{:else}<FileImage />{/if}</span
>

<style>
  .thumb {
    display: grid;
    place-items: center;
    height: 56px;
    width: 98px;
    color: var(--primary);
  }
  img {
    max-width: 100%;
    height: 56px;
    border-radius: 6px;
    object-fit: contain;
  }
</style>
