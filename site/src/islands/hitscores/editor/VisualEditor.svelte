<script lang="ts">
  import AdvancedEditor from "./AdvancedEditor.svelte";
  import ChainLinkEditor from "./ChainLinkEditor.svelte";
  import DisplaysEditor from "./DisplaysEditor.svelte";
  import ListEditor from "./ListEditor.svelte";
  import ModePicker from "./ModePicker.svelte";
  import PositionEditor from "./PositionEditor.svelte";
  import PreviewStrip from "./PreviewStrip.svelte";
  import Problems from "./Problems.svelte";
  import type { EditSession } from "./session.svelte.ts";
  import SwingSection from "./SwingSection.svelte";
  import TimingSection from "./TimingSection.svelte";

  interface Props {
    session: EditSession;
  }

  // Score regions over the replay's cuts, a text builder, previews in the scene's own text layout, problems with a fix.
  let { session }: Props = $props();

  const TABS = [
    ["scores", "Scores"],
    ["chains", "Chains"],
    ["parts", "Score parts"],
    ["misses", "Misses"],
    ["position", "Position"],
    ["advanced", "Advanced"],
  ];

  $effect(() => {
    void session.view.tab;
    session.countCuts();
  });
</script>

<Problems {session} />
<div class="hsvStripHead">
  Preview<span class="hsvFaint">
    {session.readOnly
      ? " sample hit scores"
      : " sample hit scores (paused, the scene shows your changes too)"}
  </span>
</div>
<PreviewStrip {session} />
<div class="segmented hsvTabs" role="tablist">
  {#each TABS as [key, name]}
    <button
      class={session.view.tab === key ? "active" : ""}
      role="tab"
      aria-selected={session.view.tab === key ? "true" : "false"}
      onclick={() => (session.view.tab = key)}
    >
      {name}
    </button>
  {/each}
</div>
<div class="hsvTabBody">
  {#if session.view.tab === "scores"}
    <ModePicker {session} />
    <ListEditor {session} key="judgments" />
    <SwingSection {session} />
  {:else if session.view.tab === "chains"}
    <ListEditor {session} key="chainHeadJudgments" />
    <ChainLinkEditor {session} />
  {:else if session.view.tab === "parts"}
    <p class="hint">
      A score text can show judgments of the score’s parts (the “… judgment”
      chips, with “Your format”). Each part has its own regions here; leave a
      part out and it shows nothing.
    </p>
    <ListEditor {session} key="beforeCutAngleJudgments" />
    <ListEditor {session} key="accuracyJudgments" />
    <ListEditor {session} key="afterCutAngleJudgments" />
    <ListEditor {session} key="timeDependenceJudgments" />
    <TimingSection {session} />
  {:else if session.view.tab === "misses"}
    <DisplaysEditor {session} />
  {:else if session.view.tab === "position"}
    <PositionEditor {session} />
  {:else}
    <p class="hint">
      Every field by its HitScoreVisualizer name, and the JSON itself.
    </p>
    <AdvancedEditor {session} />
  {/if}
</div>
