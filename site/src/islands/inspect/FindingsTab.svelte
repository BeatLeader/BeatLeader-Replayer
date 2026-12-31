<script lang="ts">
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

  const findings = $derived(tool.findings);
</script>

<div class="inspectScroll">
  {#if findings.length}
    <ul class="inspectFindings">
      {#each findings as finding (finding.key)}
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
              {SEVERITY[finding.severity]}{finding.total
                ? ` · ${finding.total}`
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
                        {mark.label ||
                          (mark.hand === null ? "" : HANDS[mark.hand])}
                      </span>
                    </button>
                  </li>
                {/each}
              </ul>
            {/if}
          {/if}
        </li>
      {/each}
    </ul>
  {:else}
    <p class="inspectNote">Nothing was found on this replay.</p>
  {/if}
</div>
