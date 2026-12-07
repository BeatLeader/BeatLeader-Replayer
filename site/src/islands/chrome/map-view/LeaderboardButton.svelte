<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import type { MapLeaderboard } from "./leaderboard.svelte.ts";

  interface Props {
    leaderboard: MapLeaderboard;
  }

  let { leaderboard }: Props = $props();

  const content = $derived(leaderboard.content);
</script>

<div
  id="mapLeaderboard"
  class="mapLeaderboard popoverHost"
  class:open={leaderboard.open}
  hidden={!leaderboard.shown}
  bind:this={leaderboard.element}
>
  <button
    type="button"
    class="barButton lbButton"
    aria-haspopup="dialog"
    aria-expanded={leaderboard.open}
    title="BeatLeader leaderboard of this difficulty"
    bind:this={leaderboard.button}
    onclick={(event) => {
      event.stopPropagation();
      leaderboard.toggle(!leaderboard.open);
    }}
  >
    <Icon name="trophy" />
  </button>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions, a11y_interactive_supports_focus -->
  <div
    class="popover lbPopover"
    role="dialog"
    aria-label="Leaderboard"
    onclick={(event) => event.stopPropagation()}
    onpointerover={(event) => leaderboard.pointerOver(event)}
    onpointerleave={() => leaderboard.pointerLeave()}
    onfocusin={(event) => leaderboard.focusIn(event)}
    onkeydown={(event) => leaderboard.escape(event)}
  >
    {#if content}
      <div class="popoverTitle">
        Leaderboard{#if leaderboard.head}{" "}<output>
            {leaderboard.head}
          </output>{/if}
      </div>
      {#if content.kind === "message"}
        <p class="lbEmpty">{content.text}</p>
      {:else}
        <div class="lbList" bind:this={leaderboard.list}>
          {#if content.current !== null}<button
              type="button"
              class="lbRow lbPreview"
              class:pending={leaderboard.pending === "preview"}
              aria-busy={leaderboard.pending === "preview" ? "true" : undefined}
              data-preview="1"
              title="Back to the map preview (auto-cut), at this time"
              onclick={(event) => leaderboard.backToPreview(event)}
            >
              <Icon name="cube" /><span class="lbName">
                <span>Map preview</span>
              </span><span class="lbMods">Every note cut on its beat</span>
            </button>{/if}{#each content.scores as s (s.id)}
            {@const on =
              content.current !== null &&
              String(s.id) === String(content.current)}
            {@const pending = leaderboard.pending === String(s.id)}
            <a
              class="lbRow"
              class:current={on}
              class:pending
              href={leaderboard.href(s.id)}
              data-score={s.id}
              aria-current={on ? "true" : undefined}
              aria-busy={pending ? "true" : undefined}
              title={on ? "Playing now" : `Watch ${s.name}'s replay from here`}
              onclick={(event) => leaderboard.openRow(event, s, on)}
            >
              <span class="lbRank">{s.rank}</span>{#if s.avatar}<img
                  class="lbAvatar"
                  src={s.avatar}
                  alt=""
                  loading="lazy"
                  decoding="async"
                  referrerpolicy="no-referrer"
                />{:else}<span class="lbAvatar"></span>{/if}<span
                class="lbName"
              >
                {#if s.country}<img
                    class="flag"
                    src="assets/flags/{s.country.toLowerCase()}.png"
                    alt={s.country}
                    loading="lazy"
                  />{/if}<span>{s.name}</span>
              </span><span class="lbAcc">
                {(s.accuracy * 100).toFixed(2)}%{#if s.fc}{" "}<b class="lbFc">
                    FC
                  </b>{/if}
              </span><span class="lbPp">
                {s.pp > 0 ? s.pp.toFixed(2) + "pp" : ""}
              </span><span class="lbMods">
                {s.modifiers.replace(/,/g, " ")}
              </span>
            </a>
          {:else}
            <p class="lbEmpty">No scores yet.</p>
          {/each}
        </div>
        <div class="lbNav">
          <button
            type="button"
            class="settingButton"
            disabled={content.page <= 1}
            aria-label="Previous page"
            onclick={() => leaderboard.load(content.page - 1)}
          >
            ‹
          </button><span>Page {content.page} / {content.pages}</span><button
            type="button"
            class="settingButton"
            disabled={content.page >= content.pages}
            aria-label="Next page"
            onclick={() => leaderboard.load(content.page + 1)}
          >
            ›
          </button><a
            class="lbSite"
            href="https://beatleader.com/leaderboard/global/{encodeURIComponent(
              content.id,
            )}/{content.page}"
            target="_blank"
            rel="noopener"
          >
            BeatLeader <Icon name="up-right" />
          </a>
        </div>
      {/if}
    {/if}
  </div>
</div>
