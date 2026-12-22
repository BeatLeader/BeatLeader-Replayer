<script lang="ts">
  import { on } from "svelte/events";
  import type { SeekSteps, StepOp } from "./seek-steps.svelte.ts";

  interface Props {
    steps: SeekSteps;
  }

  let { steps }: Props = $props();

  let root: HTMLElement;

  const SLOTS: readonly (0 | 1)[] = [0, 1];
  const OPS: { op: StepOp; text: string; label: string }[] = [
    { op: "half", text: "÷2", label: "Halve" },
    { op: "minus", text: "−", label: "Minus one" },
    { op: "plus", text: "+", label: "Plus one" },
    { op: "x2", text: "×2", label: "Double" },
  ];

  function wheel(slot: 0 | 1) {
    return (node: HTMLElement) =>
      on(node, "wheel", (event) => steps.wheel(event, slot), {
        passive: false,
      });
  }

  function toggle(event: MouseEvent) {
    if (!steps.coarse || (event.target as Element).closest(".precisionPopover"))
      return;
    event.stopPropagation();
    steps.open = !steps.open;
  }

  // a press elsewhere closes the editor (touches on the scene make no click)
  function pressed(event: PointerEvent) {
    if (steps.open && !root.contains(event.target as Node)) steps.open = false;
  }
</script>

<svelte:document onpointerdowncapture={pressed} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<div
  id="seekPrecision"
  class={[
    "seekPrecision popoverHost",
    steps.coarse && "coarse",
    steps.open && "open",
  ]}
  hidden={!steps.shown}
  role="group"
  aria-label="Snap precision slots"
  bind:this={root}
  onclick={toggle}
>
  <span class="precisionIcon" aria-hidden="true">⇕</span>
  {#each SLOTS as slot (slot)}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <span
      class="precisionBox"
      class:active={steps.activeSlot === slot}
      data-box={slot}
      onclick={() => !steps.coarse && steps.selectSlot(slot)}
      title={`Snap slot ${slot + 1} (press X to switch, Ctrl+wheel ×2/÷2, Ctrl+Shift+wheel ±1)`}
      {@attach wheel(slot)}
    >
      <span class="precisionSlash" aria-hidden="true">1/</span><input
        class="precisionValue"
        data-box={slot}
        data-part="d"
        type="number"
        min="1"
        step="1"
        inputmode="numeric"
        autocomplete="off"
        spellcheck="false"
        aria-label={`Snap slot ${slot + 1} denominator`}
        readonly={steps.coarse}
        tabindex={steps.coarse ? -1 : undefined}
        value={steps.slots[slot]}
        onkeydown={(event) => steps.key(event, slot)}
        onchange={(event) => steps.commit(event.currentTarget, slot)}
        onblur={(event) => steps.commit(event.currentTarget, slot)}
        onfocus={(event) => {
          if (steps.coarse) return;
          steps.selectSlot(slot);
          event.currentTarget.select();
        }}
      />
    </span>
  {/each}
  <button
    type="button"
    class="precisionOpen"
    aria-haspopup="dialog"
    aria-expanded={steps.open ? "true" : "false"}
    title="Snap precision"
    aria-label="Snap precision: slot 1 {steps.label(0)} beat, slot 2 {steps.label(1)} beat"
  ></button>
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_interactive_supports_focus, a11y_click_events_have_key_events -->
  <div
    class="popover precisionPopover"
    role="dialog"
    aria-label="Snap precision"
    onclick={(event) => event.stopPropagation()}
  >
    {#if steps.open}
      <div class="popoverTitle">Snap precision</div>
      {#each SLOTS as slot (slot)}
        <div class="precisionRow">
          <div class="precisionRowHead">
            <button
              type="button"
              class="settingButton"
              class:primary={steps.activeSlot === slot}
              onclick={() => steps.selectSlot(slot)}
            >
              Slot {slot + 1}
            </button>
            <b>{steps.label(slot)} beat</b>
          </div>
          <span class="precisionStepper">
            {#each OPS as { op, text, label }, k (op)}
              {#if k === 2}<b>1/{steps.slots[slot]}</b>{/if}
              <button
                type="button"
                class="settingButton"
                aria-label={label}
                onclick={() => steps.change(slot, op)}
              >
                {text}
              </button>
            {/each}
          </span>
          <div class="precisionSteps">
            <button
              type="button"
              class="settingButton"
              onclick={() => steps.stepBy(slot, -1)}
            >
              ◀ {steps.label(slot)}
            </button>
            <button
              type="button"
              class="settingButton primary"
              onclick={() => steps.stepBy(slot, 1)}
            >
              {steps.label(slot)} ▶
            </button>
          </div>
        </div>
      {/each}
    {/if}
  </div>
</div>
