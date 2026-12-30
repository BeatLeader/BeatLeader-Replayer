<script lang="ts">
  import type { Finding } from "../../app/anticheat/inspected.ts";
  import { clock } from "./format.ts";
  import type { InspectTool } from "./inspect.svelte.ts";

  interface Props {
    tool: InspectTool;
  }

  let { tool }: Props = $props();

  const SEVERITY = {
    critical: "Critical",
    warning: "Warning",
    notice: "Notice",
    info: "Info",
  };
  const HANDS = ["Left", "Right", "Head"];

  const findings = $derived(tool.findings.filter((finding) => !finding.aid));
  const aids = $derived(tool.findings.filter((finding) => finding.aid));
</script>

{#snippet entry(finding: Finding)}
  {@const open = tool.finding === finding}
  <li class={["inspectFinding", open && "open"]}>
    <button
      type="button"
      aria-expanded={open}
      onclick={() => tool.setFinding(finding)}
    >
      <span class="inspectDot {finding.severity}"></span>
      <span class="inspectFindingTitle">{finding.title}</span>
      <span class="inspectFindingState">
        {finding.aid ? "" : SEVERITY[finding.severity]}{finding.total
          ? `${finding.aid ? "" : " · "}${finding.total}`
          : ""}
      </span>
    </button>
    {#if open}
      {#if finding.detail}<p>{finding.detail}</p>{/if}
      {#if finding.marks.length}
        <ul class="inspectMarks">
          {#each finding.marks as mark, i (i)}
            <li>
              <button
                type="button"
                class={["inspectRow", tool.mark === mark && "active"]}
                aria-pressed={tool.mark === mark}
                title={mark.label || undefined}
                {@attach (node) => {
                  if (tool.mark === mark)
                    node.scrollIntoView({ block: "nearest" });
                }}
                onclick={() => tool.showMark(mark)}
              >
                <span class="inspectTime">{clock(mark.time)}</span>
                <span class="inspectGap">
                  {mark.label || (mark.hand === null ? "" : HANDS[mark.hand])}
                </span>
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
  </li>
{/snippet}

<div class="inspectScroll">
  {#if findings.length}
    <ul class="inspectFindings">
      {#each findings as finding (finding.key)}{@render entry(finding)}{/each}
    </ul>
  {:else}
    <p class="inspectNote">Nothing was found on this replay.</p>
  {/if}
  {#if aids.length}
    <p class="inspectHeading">Closest to the limits</p>
    <ul class="inspectFindings">
      {#each aids as finding (finding.key)}{@render entry(finding)}{/each}
    </ul>
  {/if}
</div>
