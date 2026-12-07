<svelte:options runes={true} />

<script lang="ts">
  import { setIcons, type IconPaths } from "#lib/icons.ts";
  import SettingsPanes from "./SettingsPanes.svelte";
  import SettingsTabs from "./SettingsTabs.svelte";
  import { usePanel } from "./context.ts";

  interface Props {
    icons: IconPaths;
  }

  let { icons }: Props = $props();

  setIcons(() => icons);
  const panel = usePanel();

  function click(event: MouseEvent) {
    const link = (event.target as Element).closest<HTMLElement>("[data-goto]");
    if (link?.dataset.goto) panel.goto(link.dataset.goto);
    else panel.toggleRow(event);
  }
</script>

<svelte:window
  onpointerup={() => panel.cameraPeek.peek && panel.cameraPeek.end()}
  onpointercancel={() => panel.cameraPeek.peek && panel.cameraPeek.end()}
/>

<SettingsTabs />
<!-- it takes its rows' events: the links between tabs, a click on a switch row, the camera peek -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="tab-content"
  bind:this={panel.content}
  oninputcapture={(event) => panel.write(event)}
  onchangecapture={(event) => panel.write(event)}
  onclick={click}
  ondblclick={(event) => panel.resets.resetRange(event)}
  onpointerdown={(event) => panel.cameraPeek.pointerDown(event)}
  onkeydown={(event) => panel.cameraPeek.keyDown(event)}
  onpointerover={(event) => panel.cameraPeek.hover(event)}
  onpointerleave={() => panel.cameraPeek.leave()}
  onscroll={() => panel.scrolled()}
>
  <SettingsPanes />
</div>
{#if panel.mounted}
  <div class={["panelToast", panel.resets.toastShown && "shown"]} role="status">
    {#if panel.resets.toast}
      <span>{panel.resets.toast.text}</span>
      <button
        type="button"
        class="settingButton"
        onclick={() => panel.resets.undo()}
      >
        Undo
      </button>
    {/if}
  </div>
{/if}
