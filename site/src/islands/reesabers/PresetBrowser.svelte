<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import type {
    BitName,
    PortalCard,
    PresetFile,
  } from "../../app/reesabers/types.ts";
  import type {
    ReeSabers,
    Scope,
  } from "../../app/reesabers/reesabers.svelte.ts";

  interface Props {
    ree: ReeSabers;
    scope: Scope;
  }

  // The presets portal (GET /reepresets) for the scope's parts; a card's files added to a list (or the one it opened for).
  let { ree, scope }: Props = $props();

  const rs = $derived(ree.rs!);
  const b = $derived(scope.browse);
  const mine = $derived(ree.mine());
  const refusal = $derived(ree.pickRefusal());

  function again() {
    b.page = 1;
    ree.search(scope);
  }

  function page(by: number) {
    b.page += by;
    ree.search(scope);
  }

  // the files of a card's record the scope (or the target list) takes
  function cardFiles(card: PortalCard): PresetFile[] {
    const record = card.record;
    if (!record) return [];
    return scope.target
      ? rs.filesFor(record, scope.target)
      : record.files.filter((f) =>
          scope.categories.includes(rs.categoryOfRoot(f.rootType)!),
        );
  }

  // the add buttons of a file: the target list, or each hand and both, or the category's list
  function adds(file: PresetFile): [string[], string][] {
    if (scope.target) return [[[scope.target], "Add"]];
    const cat = rs.categoryOfRoot(file.rootType)!;
    if (cat.lists.length === 2)
      return [
        [[cat.lists[0]], "Left"],
        [[cat.lists[1]], "Right"],
        [cat.lists, "Both"],
      ];
    return [[cat.lists, "Add"]];
  }
</script>

{#snippet chips(items: BitName[], mask: number, set: (mask: number) => void)}
  <div class="rsChips">
    {#each items as { bit, name }}
      <button
        type="button"
        class={["rsChip", mask & bit && "active"]}
        aria-pressed={mask & bit ? "true" : "false"}
        onclick={() => {
          set(mask ^ bit);
          again();
        }}
      >
        {name}
      </button>
    {/each}
  </div>
{/snippet}

<div class="rsBrowse">
  {#if refusal}<p class="hint">{refusal}</p>{/if}
  {#if scope.target}
    <p class="hint">
      Adding to: {rs.listOf(scope.target)!.name}.
      <button
        type="button"
        class="linkButton inlineLink"
        onclick={() => ree.show(scope, "browse")}
      >
        Any list
      </button>
    </p>
  {/if}
  <div class="rsBar">
    <input
      type="search"
      class="rsSearch"
      placeholder="Search presets or authors"
      value={b.search}
      aria-label="Search presets"
      oninput={(e) => ree.typed(scope, e.currentTarget.value)}
    />
    <select
      class="settingSelect"
      aria-label="Sort"
      onchange={(e) => {
        b.sort = e.currentTarget.value;
        again();
      }}
    >
      {#each rs.SORTS as [key, name]}<option
          value={key}
          selected={key === b.sort}
        >
          {name}
        </option>{/each}
    </select>
    <button
      type="button"
      class={["iconButton rsIconButton", b.order === "desc" && "rsDesc"]}
      title={b.order === "desc"
        ? "Descending (click for ascending)"
        : "Ascending (click for descending)"}
      aria-label={b.order === "desc"
        ? "Descending (click for ascending)"
        : "Ascending (click for descending)"}
      onclick={() => {
        b.order = b.order === "desc" ? "asc" : "desc";
        again();
      }}
    >
      <Icon name="arrow-up" />
    </button>
  </div>
  {@render chips(
    rs.PARTS.filter((p) => p.bit & scope.parts),
    b.parts,
    (v) => (b.parts = v),
  )}
  {@render chips(rs.TAGS, b.tags, (v) => (b.tags = v))}
  {#if b.error}<p class="hint error">{b.error}</p>{/if}
  {#if b.loading && !b.cards}<p class="hint">Loading presets...</p>{/if}
  {#if b.cards && !b.cards.length && !b.error}<p class="hint">
      No preset matches.
    </p>{/if}
  <div class={["rsGrid", b.loading && "rsLoading"]}>
    {#each b.cards || [] as card (card.id)}
      {@const parts = ree.shown
        .filter((c) => card.parts & c.part)
        .map((c) => c.name)}
      <div class="rsCard">
        {#if card.cover}<img
            class="rsCardCover"
            src={card.cover}
            alt=""
            loading="lazy"
          />{:else}<div class="rsCardCover rsNoCover">
            <Icon name="saber-presets" />
          </div>{/if}
        <div class="rsCardBody">
          <div class="rsCardName" title={card.name}>{card.name}</div>
          <div class="rsGroupSub">
            {[card.owner ? `by ${card.owner}` : null, parts.join(", ")]
              .filter(Boolean)
              .join(" · ")}
          </div>
          {#each cardFiles(card) as file}
            <div class="rsFile">
              <span class="rsFileName" title={file.name}>{file.name}</span><span
                class="rsBadge"
              >
                {rs.ROOT_NAMES[file.rootType ?? -1]}
              </span><span class="rsFileButtons">
                {#each adds(file) as [lists, label]}
                  {@const full = lists.some(
                    (k) => mine.equipped[k].length >= rs.MAX_GROUPS,
                  )}
                  <button
                    type="button"
                    class="settingButton rsAdd"
                    disabled={full || !!refusal}
                    title={refusal ??
                      (full
                        ? `At most ${rs.MAX_GROUPS} groups per list`
                        : `Add to ${lists.map((k) => rs.listOf(k)!.name).join(" and ")}`)}
                    onclick={() =>
                      ree.add(scope, card, card.record!, file.id, lists)}
                  >
                    {label}
                  </button>
                {/each}
              </span>
            </div>
          {/each}
        </div>
      </div>
    {/each}
  </div>
  <div class="rsPager">
    <button
      type="button"
      class="iconButton rsIconButton"
      title="Previous page"
      aria-label="Previous page"
      disabled={b.page <= 1}
      onclick={() => page(-1)}
    >
      <Icon name="arrow-left" />
    </button>
    <span class="rowValue">Page {b.page} of {b.pages}</span>
    <button
      type="button"
      class="iconButton rsIconButton"
      title="Next page"
      aria-label="Next page"
      disabled={b.page >= b.pages}
      onclick={() => page(1)}
    >
      <Icon name="arrow-right" />
    </button>
  </div>
</div>
