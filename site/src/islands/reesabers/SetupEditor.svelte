<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import type {
    ReeSabers,
    Scope,
  } from "../../app/reesabers/reesabers.svelte.ts";
  import GroupRow from "./GroupRow.svelte";

  interface Props {
    ree: ReeSabers;
    scope: Scope;
  }

  // The viewer's own setup: the scope's categories, each list's stacked groups.
  let { ree, scope }: Props = $props();

  const rs = $derived(ree.rs!);
  const mine = $derived(ree.mine());
  const note = $derived(ree.mineNote());

  $effect(() => ree.fetchNames(mine));

  function clear() {
    const next = ree.mine();
    for (const k of scope.lists) next.equipped[k] = [];
    ree.saveMine(next);
  }
</script>

<div class="rsSetup">
  {#if note}
    <p class="hint">
      {note.text}{#if note.showMine}<button
          type="button"
          class="linkButton inlineLink"
          onclick={() => ree.setSource("mine")}
        >
          Show mine
        </button>{/if}
    </p>
  {/if}
  {#each scope.categories as cat}
    <div class={["rsCategory", !cat.drawn && "rsUndrawn"]}>
      <div class="rsCatHead">
        <span class="rsCatName" title={cat.drawn && cat.note ? cat.note : ""}>
          {cat.name}
        </span>{#if !cat.drawn}<span
            class="rsBadge"
            title={`Kept in the setup and saved with it. ${cat.note}`}
          >
            not drawn
          </span>{/if}
      </div>
      {#each cat.lists as key}
        {@const list = rs.listOf(key)!}
        {@const groups = mine.equipped[key]}
        {@const full = groups.length >= rs.MAX_GROUPS}
        <div class="rsList">
          <div class="rsListHead">
            <span class="rsListName">{list.name}</span><button
              type="button"
              class="linkButton"
              disabled={full}
              title={full
                ? `At most ${rs.MAX_GROUPS} groups`
                : "Add a preset from the portal"}
              onclick={() => ree.show(scope, "browse", key)}
            >
              <Icon name="plus" />Add
            </button>
          </div>
          {#each groups as group, i}
            <GroupRow {ree} {group} listKey={key} index={i} />
          {/each}
          {#if !groups.length}<p class="hint rsEmpty">Empty</p>{/if}
        </div>
      {/each}
    </div>
  {/each}
  <div class="buttonRow">
    <button
      type="button"
      class="settingButton"
      title="Copy a link that shows your setup to anyone opening it."
      onclick={() => ree.copyLink()}
    >
      <Icon name="link" />Copy link
    </button>
    <button
      type="button"
      class="settingButton"
      title="Empty the lists above."
      disabled={!scope.lists.some((k) => mine.equipped[k].length)}
      onclick={clear}
    >
      <Icon name="trash-can" />Clear
    </button>
  </div>
</div>
