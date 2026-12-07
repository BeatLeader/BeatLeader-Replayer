<script lang="ts">
  import { on } from "svelte/events";
  import type { SeekSteps, StepOp, StepPart } from "./seek-steps.svelte.ts";

  interface Props {
    steps: SeekSteps;
  }

  let { steps }: Props = $props();

  let root: HTMLElement;

  const BOXES = [
    { box: 0, name: "Wheel", title: "Mouse wheel over the scene" },
    {
      box: 1,
      name: "Ctrl + wheel",
      title: "Ctrl + mouse wheel over the scene",
    },
  ];
  const PARTS: { part: StepPart; name: string }[] = [
    { part: 0, name: "numerator" },
    { part: 1, name: "denominator" },
  ];
  const OPS: { op: StepOp; text: string; label: string }[] = [
    { op: "half", text: "÷2", label: "Halve" },
    { op: "minus", text: "−", label: "Minus one" },
    { op: "plus", text: "+", label: "Plus one" },
    { op: "x2", text: "×2", label: "Double" },
  ];

  function wheel(box: number, part: StepPart) {
    return (node: HTMLElement) =>
      on(node, "wheel", (event) => steps.wheel(event, box, part), {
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
  aria-label="Seek steps in beats"
  bind:this={root}
  onclick={toggle}
>
  <span class="precisionIcon" aria-hidden="true">⇕</span>
  {#each BOXES as { box, name, title } (box)}
    <span
      class="precisionBox"
      data-box={box}
      title="{title}: steps of this many beats (scroll over a value: x2 / ÷2, Shift + scroll: ±1)"
    >
      {#each PARTS as { part, name: partName }, i (part)}{#if i}<span
            class="precisionSlash"
            aria-hidden="true"
          >
            /
          </span>{/if}<input
          class="precisionValue"
          data-box={box}
          data-part={part ? "d" : "n"}
          type="text"
          inputmode="numeric"
          maxlength="2"
          autocomplete="off"
          spellcheck="false"
          role="spinbutton"
          aria-valuemin="1"
          aria-valuemax="64"
          aria-valuenow={steps.values[box][part]}
          aria-label="{name} step, {partName} (beats)"
          readonly={steps.coarse}
          tabindex={steps.coarse ? -1 : undefined}
          value={String(steps.values[box][part])}
          onkeydown={(event) => steps.key(event, box, part)}
          onchange={(event) => steps.commit(event.currentTarget, box, part)}
          onblur={(event) => steps.commit(event.currentTarget, box, part)}
          onfocus={(event) => !steps.coarse && event.currentTarget.select()}
          {@attach wheel(box, part)}
        />{/each}
    </span>
  {/each}
  <button
    type="button"
    class="precisionOpen"
    aria-haspopup="dialog"
    aria-expanded={steps.open ? "true" : "false"}
    title="Seek steps"
    aria-label="Seek steps: wheel {steps.label(
      0,
    )} beat, Ctrl + wheel {steps.label(1)} beat"
  ></button>
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_interactive_supports_focus, a11y_click_events_have_key_events -->
  <div
    class="popover precisionPopover"
    role="dialog"
    aria-label="Seek steps"
    onclick={(event) => event.stopPropagation()}
  >
    {#if steps.open}
      <div class="popoverTitle">Seek steps</div>
      {#each BOXES as { box, name } (box)}
        <div class="precisionRow">
          <div class="precisionRowHead">
            <span>{name}</span><b>{steps.label(box)} beat</b>
          </div>
          {#each PARTS as { part }, i (part)}
            {#if i}<span class="precisionOver">over</span>{/if}
            <span class="precisionStepper">
              {#each OPS as { op, text, label }, k (op)}
                {#if k === 2}<b>{steps.values[box][part]}</b>{/if}
                <button
                  type="button"
                  class="settingButton"
                  aria-label={label}
                  onclick={() => steps.change(box, part, op)}
                >
                  {text}
                </button>
              {/each}
            </span>
          {/each}
          <div class="precisionSteps">
            <button
              type="button"
              class="settingButton"
              onclick={() => steps.stepBy(box, -1)}
            >
              ◀ {steps.label(box)}
            </button>
            <button
              type="button"
              class="settingButton primary"
              onclick={() => steps.stepBy(box, 1)}
            >
              {steps.label(box)} ▶
            </button>
          </div>
        </div>
      {/each}
    {/if}
  </div>
</div>
