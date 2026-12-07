<script lang="ts">
  import { MAX_TEXT, type Emote } from "../../../app/live/shell/index.ts";
  import type { ChatComposer } from "./composer.svelte.ts";

  interface Props {
    composer: ChatComposer;
  }

  // The composer with its `!` / `@` dropdown and the emote picker above it; guests get the login line.
  let { composer }: Props = $props();

  const c = $derived(composer.view);
  const keep = (event: MouseEvent) => event.preventDefault();
</script>

<div class="lcComposer">
  <div class="lcDrop glass" role="listbox" hidden={!composer.dropView}>
    {#each composer.dropView?.items ?? [] as item, k (k)}
      {@const at = k === composer.dropView?.at}
      <button
        type="button"
        class={[
          "lcDropItem",
          at && "at",
          item.chatter && !item.chatter.online && "away",
        ]}
        role="option"
        aria-selected={at}
        onmousedown={keep}
        onclick={() => composer.pickDrop(k)}
      >
        {#if item.command}<span class="lcCmd">{item.command.label}</span><span
            class="lcDropSub"
          >
            {item.command.usage}
          </span><span class="lcDropDesc">
            {item.command.description}
          </span>{#if item.command.kind}<span class="lcDropKind">
              {item.command.kind}
            </span>{/if}{:else}<img
            class="lcDropAvatar"
            src={item.chatter.avatar}
            alt=""
          />{#if item.chatter.badge}<span
              class="lcRole {item.chatter.badge.class}"
            >
              {item.chatter.badge.label}
            </span>{/if}<span class="lcDropName">{item.chatter.name}</span><span
            class="lcDropSub"
          >
            {item.chatter.online ? "here" : "left"}
          </span>{/if}
      </button>
    {/each}
  </div>
  <div
    class="lcPicker glass"
    hidden={!composer.picker || !composer.pickerOpen}
    bind:this={composer.pickerEl}
  >
    {#if composer.picker && composer.pickerOpen}
      {@render group(composer.picker.channelTitle, composer.picker.channel)}
      {@render group("BeatLeader emotes", composer.picker.global)}
    {/if}
  </div>
  <div class="lcReplyTo" hidden={!c?.reply}>
    {#if c?.reply}<span>{c.reply}</span><button
        type="button"
        class="lcLink"
        title="Not a reply"
        onclick={() => composer.cancelReply()}
      >
        ✕
      </button>{/if}
  </div>
  <div class="lcErr" hidden={!composer.errorLine}>
    {composer.errorLine ?? ""}
  </div>
  <div class="lcInputRow" hidden={!!c?.guest}>
    <button
      type="button"
      class="lcIcon lcEmoteBtn"
      title="Emotes"
      aria-label="Emotes"
      hidden={!composer.picker}
      bind:this={composer.emoteButton}
      onclick={(event) => composer.toggleEmotes(event)}
    >
      ☺
    </button>
    <input
      class="lcInput"
      type="text"
      maxlength={MAX_TEXT}
      placeholder={c ? c.placeholder : "Send a message"}
      aria-label="Chat message"
      disabled={!!c?.disabled}
      bind:value={composer.text}
      bind:this={composer.input}
      onkeydown={(event) => composer.keydown(event)}
      oninput={() => composer.updateDrop()}
      onclick={() => composer.updateDrop()}
      onblur={() => composer.blurred()}
    />
    <button
      type="button"
      class="lcSend"
      disabled={!!c?.disabled}
      onclick={() => composer.send()}
    >
      Send
    </button>
  </div>
  <div class="lcCount">{composer.count}</div>
  <div class="lcLogin" hidden={!c?.guest}>
    {#if c?.guest}<a
        href="https://beatleader.com/signin"
        target="_blank"
        rel="noopener"
      >
        Log in on BeatLeader
      </a> to chat and vote. Guests can watch and read the chat.{/if}
  </div>
</div>

{#snippet group(title: string, emotes: Emote[])}
  {#if emotes.length}
    <div class="lcSec">{title}</div>
    <div class="lcPickerGrid">
      {#each emotes as emote (emote.code)}
        <button
          type="button"
          class="lcPickerItem"
          title={emote.code}
          onmousedown={keep}
          onclick={() => composer.pickEmote(emote)}
        >
          <img
            class="lcPickerImg"
            src={emote.url}
            alt={emote.code}
            title={emote.code}
            loading="lazy"
            decoding="async"
            draggable="false"
          />
        </button>
      {/each}
    </div>
  {/if}
{/snippet}
