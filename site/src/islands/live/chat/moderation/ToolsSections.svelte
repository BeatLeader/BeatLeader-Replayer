<script lang="ts">
  import { ROLES } from "../../../../app/live/shell/index.ts";
  import CommandForm from "./CommandForm.svelte";
  import ConfirmButton from "../ConfirmButton.svelte";
  import EmoteUpload from "./EmoteUpload.svelte";
  import type { ChatTools } from "./chat-tools.svelte.ts";

  interface Props {
    tools: ChatTools;
  }

  // The drawer's tools for moderators: the request settings, the channel's commands, the emotes.
  let { tools }: Props = $props();

  const v = $derived(tools.view);
  const stop = (event: KeyboardEvent) => event.stopPropagation();
</script>

{#if v}
  {#if v.note}<div class="lcOk">{v.note}</div>{/if}
  {#if v.requests}
    <div class="lcSec">Song requests</div>
    {#each v.requests as row, k (k)}
      {#if row.kind === "toggle"}
        <label class="lcRow">
          {row.label}<input
            type="checkbox"
            checked={row.on}
            onchange={(event) =>
              tools.setRequests({ [row.key]: event.currentTarget.checked })}
          />
        </label>
      {:else if row.kind === "number"}
        <label class="lcRow">
          {row.label}<input
            class="lcNum"
            type="number"
            min={row.min}
            max={row.max}
            value={row.value}
            onkeydown={stop}
            onchange={(event) => tools.setNumber(row, event.currentTarget)}
          />{#if row.unit}<span class="lcUnit">{row.unit}</span>{/if}
        </label>
      {:else if row.kind === "length"}
        <label class="lcRow">
          Longest song<select
            class="lcInput lcSmall"
            value={row.value}
            onchange={(event) =>
              tools.setRequests({ maxDuration: +event.currentTarget.value })}
          >
            {#each row.options as [value, label] (value)}<option {value}>
                {label}
              </option>{/each}
          </select>
        </label>
      {:else if row.kind === "standardOnly"}
        <label class="lcRow">
          Standard maps only<input
            type="checkbox"
            checked={row.on}
            onchange={(event) =>
              tools.setRequests({
                modes: event.currentTarget.checked ? ["Standard"] : [],
              })}
          />
        </label>
      {:else}
        <label class="lcRow">
          Who may request<select
            class="lcInput lcSmall"
            value={row.value}
            onchange={(event) =>
              tools.setRequests({ minRole: event.currentTarget.value })}
          >
            {#each ROLES.slice(0, 3) as [value, label] (value)}<option {value}>
                {label}
              </option>{/each}
          </select>
        </label>
      {/if}
    {/each}
  {/if}
  {#if v.commands}
    <div class="lcSec">Commands</div>
    {#if !v.commands.length}<div class="lcNone">
        No commands of this channel yet.
      </div>{/if}
    {#each v.commands as c, k (k)}
      <div class="lcPerson">
        <span class="lcCmd">{c.name}</span><span class="lcPersonWhat">
          {c.what}
        </span><button
          type="button"
          class="lcLink"
          onclick={() => tools.edit(c.command)}
        >
          Edit
        </button><ConfirmButton
          class="lcLink warn"
          label="Delete"
          sure="Sure?"
          onsure={() => tools.deleteCommand(c.command)}
        />
      </div>
    {/each}
    {#if tools.editing}
      {#key tools.editing}<CommandForm {tools} command={tools.editing} />{/key}
    {:else}
      <button type="button" class="lcBtn" onclick={() => tools.newCommand()}>
        New command
      </button>
    {/if}
  {/if}
  {#if v.emotes}
    <div class="lcSec">Emotes</div>
    {#if !v.emotes.cells.length}
      <div class="lcNone">No emotes yet: upload one below.</div>
    {:else}
      <div class="lcEmoteAdmin">
        {#each v.emotes.cells as cell, k (k)}
          <div class="lcEmoteCell">
            <img
              class="lcPickerImg"
              src={cell.emote.url}
              alt={cell.emote.code}
              title={cell.emote.code}
              loading="lazy"
              decoding="async"
              draggable="false"
            /><span class="lcEmoteCode">{cell.label}</span><button
              type="button"
              class="lcLink"
              onclick={() => tools.rename(cell)}
            >
              Rename
            </button><ConfirmButton
              class="lcLink warn"
              label="Delete"
              sure="Sure?"
              onsure={() => tools.deleteEmote(cell)}
            />
          </div>
        {/each}
      </div>
    {/if}
    {#key v.emotes.admin}<EmoteUpload {tools} emotes={v.emotes} />{/key}
  {/if}
{/if}
