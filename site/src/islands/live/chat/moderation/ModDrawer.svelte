<script lang="ts">
  import type {
    ModDrawerView,
    PersonView,
  } from "../../../../app/live/shell/index.ts";
  import ConfirmButton from "../ConfirmButton.svelte";
  import PollForm from "./PollForm.svelte";
  import ToolsSections from "./ToolsSections.svelte";
  import type { ChatPanel } from "../chat-panel.svelte.ts";

  interface Props {
    panel: ChatPanel;
  }

  // The moderation drawer: the chat's settings, polls, the moderators' tools, the team, timeouts and bans, the log.
  let { panel }: Props = $props();

  const d = $derived(panel.moderation.view);
</script>

<div class="liveMod glass" hidden={!panel.moderation.shown}>
  {#if d}
    <div class="lcSec">Chat settings</div>
    {@render toggle(d.toggles[0])}
    <label class="lcRow">
      Slow mode<input
        type="range"
        min="0"
        max="300"
        step="5"
        value={d.slow.value}
        oninput={(event) =>
          panel.moderation.slowInput(event.currentTarget.value)}
        onchange={(event) =>
          panel.moderation.slowChange(event.currentTarget.value)}
      /><output>{panel.moderation.slowText}</output>
    </label>
    {#each d.toggles.slice(1) as t (t.key)}{@render toggle(t)}{/each}
    <div class="lcRow">
      <button
        type="button"
        class="lcBtn"
        disabled={!d.pollEnabled}
        onclick={() => panel.moderation.openPollForm()}
      >
        {d.pollLabel}
      </button>
      <ConfirmButton
        class="lcBtn warn"
        label="Clear chat"
        sure="Clear everyone’s chat?"
        onsure={() => panel.mod("clearChat")}
      />
    </div>
    {#key panel.moderation.pollForm}{#if panel.moderation.pollForm}<PollForm
          {panel}
        />{/if}{/key}
    <ToolsSections tools={panel.tools} />
    {#if d.people}
      <div class="lcSec">Moderators and VIPs</div>
      {#each d.people.team as p, k (k)}{@render person(p)}{/each}
      {#if !d.people.team.length}<div class="lcNone">
          None yet: a name’s menu in the chat makes one.
        </div>{/if}
      <div class="lcSec">Timeouts and bans</div>
      {#each d.people.punished as p, k (k)}{@render person(p)}{/each}
      {#if !d.people.punished.length}<div class="lcNone">Nobody.</div>{/if}
    {/if}
    <div class="lcSec">Moderation log</div>
    {#each d.log as line, k (k)}<div class="lcLog">{line}</div>{/each}
    {#if !d.log.length}<div class="lcNone">
        What moderators do from now on shows here.
      </div>{/if}
  {/if}
</div>

{#snippet toggle(t: ModDrawerView["toggles"][number])}
  <label class="lcRow">
    {t.label}<input
      type="checkbox"
      checked={t.on}
      onchange={(event) =>
        panel.moderation.setting(t.key, t.on, event.currentTarget)}
    />
  </label>
{/snippet}

{#snippet person(p: PersonView)}
  <div class="lcPerson">
    <span class="lcPersonName">{p.name}</span><span class="lcPersonWhat">
      {p.what}
    </span>{#if p.action}{@const c = p.action.command}<button
        type="button"
        class="lcLink"
        onclick={() => panel.mod(c.action, c.fields)}
      >
        {p.action.label}
      </button>{/if}
  </div>
{/snippet}
