<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import type {
    CustomModelsView,
    Kind,
  } from "../../custom-model-views.svelte.ts";
  import ModelIcon from "./ModelIcon.svelte";

  interface Props {
    models: CustomModelsView;
    kind: Kind;
  }

  let { models, kind }: Props = $props();

  const info = $derived(models.info(kind));
  const browsing = $derived(models.browsing[kind]);
  const page = $derived(browsing.page);
  let typing: ReturnType<typeof setTimeout> | undefined;

  $effect(() => {
    const shown = models.browsing[kind];
    if (!shown.page && !shown.loading && !shown.error) models.browse(kind);
  });

  function again(first = true) {
    if (first) browsing.query.page = 1;
    models.browse(kind);
  }

  function typed(text: string) {
    browsing.query.search = text;
    clearTimeout(typing);
    typing = setTimeout(() => again(), 300);
  }

  function toggle(tag: string) {
    const tags = browsing.query.tags;
    browsing.query.tags = tags.includes(tag)
      ? tags.filter((t) => t !== tag)
      : [...tags, tag];
    again();
  }
</script>

<div class="rsBrowse cmBrowse">
  <div class="rsBar">
    <input
      type="search"
      class="rsSearch"
      placeholder="Search models, authors or tags"
      aria-label="Search BeatMods"
      value={browsing.query.search}
      oninput={(e) => typed(e.currentTarget.value)}
    />
    <select
      class="settingSelect"
      aria-label="Sort"
      onchange={(e) => {
        browsing.query.sort = e.currentTarget.value;
        again();
      }}
    >
      {#each info.sorts as sort (sort.id)}
        <option value={sort.id} selected={sort.id === browsing.query.sort}>
          {sort.label}
        </option>
      {/each}
    </select>
  </div>
  {#if info.platforms.length > 1}
    <div class="rsChips" role="group" aria-label="Platform">
      {#each info.platforms as platform, index (platform.type)}
        <button
          type="button"
          class={["rsChip", browsing.query.platform === index && "active"]}
          aria-pressed={browsing.query.platform === index ? "true" : "false"}
          onclick={() => {
            browsing.query.platform = index;
            browsing.query.tags = [];
            again();
          }}
        >
          {platform.label}
        </button>
      {/each}
    </div>
  {/if}
  {#if page && page.chips.length}
    <div class="rsChips" role="group" aria-label="Tags">
      {#each page.chips as tag (tag)}
        <button
          type="button"
          class={["rsChip", browsing.query.tags.includes(tag) && "active"]}
          aria-pressed={browsing.query.tags.includes(tag) ? "true" : "false"}
          onclick={() => toggle(tag)}
        >
          {tag}
        </button>
      {/each}
    </div>
  {/if}
  {#if browsing.error}<p class="hint error" role="status">
      {browsing.error}
    </p>{/if}
  {#if browsing.loading && !page}<p class="hint">Loading BeatMods…</p>{/if}
  {#if page}<p class="hint">{page.line}</p>{/if}
  <div class={["rsGrid", browsing.loading && "rsLoading"]}>
    {#each page?.cards ?? [] as card (card.id)}
      {@const active = models.cardActive(kind, card.source)}
      <div class="rsCard" data-card={card.id} title={card.title}>
        <ModelIcon
          src={card.icon}
          video={card.video}
          {kind}
          class="rsCardCover cmCardCover"
        />
        <div class="rsCardBody">
          <div class="rsCardName" title={card.name}>{card.name}</div>
          <div class="rsGroupSub">{card.sub}</div>
          <div class="rsFile">
            <a
              class="iconButton rsIconButton"
              href={card.page}
              target="_blank"
              rel="noopener noreferrer"
              title="Open on BeatMods"
              aria-label="Open {card.name} on BeatMods"
            >
              <Icon name="up-right-from-square" />
            </a>
            <span class="rsFileButtons">
              {#each info.buttons as button, index (button.label)}
                <button
                  type="button"
                  class={["settingButton rsAdd", active[index] && "cmOn"]}
                  disabled={!!card.refusal}
                  title={card.refusal ?? button.title}
                  aria-pressed={active[index] ? "true" : "false"}
                  onclick={() => models.useCard(kind, index, card)}
                >
                  {button.label}
                </button>
              {/each}
            </span>
          </div>
        </div>
      </div>
    {/each}
  </div>
  {#if page && page.pages > 1}
    <div class="rsPager">
      <button
        type="button"
        class="iconButton rsIconButton"
        title="Previous page"
        aria-label="Previous page"
        disabled={page.page <= 1}
        onclick={() => {
          browsing.query.page = page.page - 1;
          again(false);
        }}
      >
        <Icon name="arrow-left" />
      </button>
      <span class="rowValue">Page {page.page} of {page.pages}</span>
      <button
        type="button"
        class="iconButton rsIconButton"
        title="Next page"
        aria-label="Next page"
        disabled={page.page >= page.pages}
        onclick={() => {
          browsing.query.page = page.page + 1;
          again(false);
        }}
      >
        <Icon name="arrow-right" />
      </button>
    </div>
  {/if}
</div>
