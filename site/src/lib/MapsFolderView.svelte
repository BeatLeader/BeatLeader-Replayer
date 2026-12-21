<script lang="ts">
  import { onDestroy } from "svelte";
  import Icon from "#lib/Icon.svelte";
  import type {
    MapCard,
    MapsFolder,
  } from "../app/library/maps-folder.svelte.ts";

  interface Props {
    folder: MapsFolder | null;
    // the editor's list: a map opens in the editor
    edit?: boolean;
  }

  // null on the server and until the island is in
  let { folder, edit = false }: Props = $props();
  let input: HTMLInputElement | undefined = $state();

  const cardOf = new WeakMap<Element, MapCard>();
  const seen =
    typeof IntersectionObserver === "function"
      ? new IntersectionObserver(
          (entries) =>
            entries.forEach((entry) => {
              const card = cardOf.get(entry.target);
              if (!entry.isIntersecting || !card) return;
              seen?.unobserve(entry.target);
              folder?.cover(card);
            }),
          { root: null, rootMargin: "200px" },
        )
      : null;

  onDestroy(() => seen?.disconnect());

  // the cover is read when its card scrolls into view
  function coverWhenSeen(card: MapCard) {
    return (node: HTMLElement) => {
      if (!seen) {
        folder?.cover(card);
        return;
      }
      cardOf.set(node, card);
      seen.observe(node);
      return () => seen.unobserve(node);
    };
  }

  function filesPicked(event: Event & { currentTarget: HTMLInputElement }) {
    const files = [...(event.currentTarget.files ?? [])];
    event.currentTarget.value = "";
    folder?.pickedFiles(files, edit);
  }

  function choose() {
    if (folder?.supported) folder.pick(edit);
    else input?.click();
  }
</script>

<div class="localBar">
  <input
    type="search"
    class="localFilter"
    placeholder="Filter: song, artist, mapper"
    aria-label="Filter your maps"
    spellcheck="false"
    value={folder ? folder.filter : undefined}
    oninput={(event) => folder?.setFilter(event.currentTarget.value)}
  />
  <label
    class="localWipSwitch"
    title="Your work in progress: CustomWIPLevels instead of CustomLevels"
  >
    <span>WIP</span><span class="switch">
      <input
        type="checkbox"
        class="localWip"
        aria-label="Work in progress maps (CustomWIPLevels)"
        checked={folder?.kind === "wip"}
        onchange={(event) =>
          folder?.setKind(event.currentTarget.checked ? "wip" : "levels")}
      /><span class="slider"></span>
    </span>
  </label>
  <button
    type="button"
    class="startIconButton localRefresh"
    title="Read the folder again"
    aria-label="Read the folder again"
    onclick={() => folder?.refresh()}
  >
    <Icon name="rotate-right" />
  </button>
  <button
    type="button"
    class="startOpen localPick"
    title="Your Beat Saber folder, CustomLevels or CustomWIPLevels, or one map's folder"
    onclick={choose}
  >
    Choose folder
  </button>
</div>
<div class="localInfo">
  <span class="localWhere">{folder?.where ?? ""}</span><button
    type="button"
    class="linkButton inlineLink localGrant"
    hidden={!folder?.grantShown}
    onclick={() => folder?.grant()}
  >
    Allow reading it
  </button>
</div>
<p class="startHint localStatus" aria-live="polite">
  {folder?.status ?? ""}{edit ? "" : (folder?.reload ?? "")}
</p>
{#if edit}
  <!-- prettier-ignore -->
  <p class="startHint localNote" hidden={!folder?.noteShown}>This browser cannot keep a folder open (only Chrome and Edge can): a chosen folder is read once, and maps save as zips only.</p>
{:else}
  <!-- prettier-ignore -->
  <p class="startHint localNote" hidden={!folder?.noteShown}>This browser cannot keep a folder open (only Chrome and Edge can): a chosen folder is read once, and a map does not reload when you save it. A map's zip can be dropped on the page too.</p>
{/if}
<input
  type="file"
  class="localInput"
  webkitdirectory
  multiple
  hidden
  bind:this={input}
  onchange={filesPicked}
/>
<div class="startItems localItems" role="list">
  {#if folder}
    {#each folder.cards as card, i (card.key)}
      <!-- svelte-ignore a11y_no_interactive_element_to_noninteractive_role, a11y_invalid_attribute -->
      <a
        class="startItem localItem"
        role="listitem"
        href="#"
        data-i={i}
        title={card.folder}
        onclick={(event) => {
          event.preventDefault();
          if (edit) folder.edit(card);
          else folder.open(card);
        }}
      >
        {#if card.cover}<img
            class="startCover"
            alt=""
            decoding="async"
            src={card.cover}
          />{:else}<span
            class="startCover"
            data-cover={i}
            {@attach coverWhenSeen(card)}
          ></span>{/if}<span class="startText">
          <span class="startSong">
            {card.song}{#if card.sub}{" "}<small>{card.sub}</small>{/if}
          </span><span class="startSub">{card.byline}</span><span
            class="startSub localDiffs"
          >
            {#each card.diffs as diff, k (k)}<span
                class="diffBadge"
                data-diff={diff.name}
                title={diff.name}
              >
                {diff.short}
              </span>{/each}{#if card.others}<span class="startMode">
                +{card.others}
              </span>{/if}<span class="localAgo">{card.ago}</span>
          </span>
        </span>
      </a>
    {/each}{#if folder.more > 0}<button
        type="button"
        class="settingButton localMore"
        onclick={() => folder.showMore()}
      >
        Show more ({folder.more})
      </button>{/if}
  {/if}
</div>
