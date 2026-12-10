<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import type {
    ReeSabers,
    Scope,
  } from "../../app/reesabers/reesabers.svelte.ts";
  import type { Effect } from "../../app/reesabers/types.ts";
  import GroupRow from "./GroupRow.svelte";
  import VisibilityRows from "./VisibilityRows.svelte";

  interface Props {
    ree: ReeSabers;
    scope: Scope;
  }

  // The viewer's own setup: the scope's categories, each list's stacked groups and the base game effects, the
  // presets loaded from this device or a link.
  let { ree, scope }: Props = $props();

  const CUSTOM = 3;

  const rs = $derived(ree.rs!);
  const mine = $derived(ree.mine());
  const note = $derived(ree.mineNote());
  const notice = $derived(ree.localNotice());

  let fileInput: HTMLInputElement | undefined = $state();
  let urlText = $state("");

  $effect(() => ree.fetchNames(mine));

  function clear() {
    const next = ree.mine();
    for (const k of scope.lists) next.equipped[k] = [];
    ree.saveMine(next);
  }

  function copyFromOtherHand(key: string, question: string | null) {
    if (question && !window.confirm(question)) return;
    ree.copyOtherHand(key);
  }

  function effectTitle(effect: Effect, mode: number): string {
    const said = rs.EFFECT_MODES[mode]?.[1];
    return said ? `${effect.description}. ${said}` : `${effect.description}.`;
  }

  async function loadUrl(e: SubmitEvent) {
    e.preventDefault();
    if (await ree.loadLocalUrl(urlText)) urlText = "";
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
    {@const effects = rs.EFFECTS.filter((e) => e.category === cat.id)}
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
        {@const copy = cat.id === "sabers" ? rs.copyHand(mine, key) : null}
        <div class="rsList">
          <div class="rsListHead">
            <span class="rsListName">{list.name}</span><span
              class="rsListButtons"
            >
              {#if copy}<button
                  type="button"
                  class="linkButton"
                  disabled={!copy.enabled}
                  title={copy.title}
                  onclick={() => copyFromOtherHand(key, copy.question)}
                >
                  <Icon name="copy" />{copy.label}
                </button>{/if}<button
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
            </span>
          </div>
          {#each groups as group, i}
            <GroupRow {ree} {group} listKey={key} index={i} />
          {/each}
          {#if !groups.length}<p class="hint rsEmpty">Empty</p>{/if}
        </div>
      {/each}
      {#if effects.length}
        <div class="rsList rsEffects">
          <div class="rsListHead">
            <span class="rsListName">Base game effects</span>
          </div>
          {#each effects as effect}
            {@const setting = mine.preferences?.effects[effect.key]}
            {@const mode = setting ? setting.mode : 0}
            <div class="row" title={effectTitle(effect, mode)}>
              <span class="rowLabel">
                {effect.name}{#if !effect.drawn}<span
                    class="rsBadge"
                    title={rs.EFFECTS_NOT_DRAWN}
                  >
                    not drawn
                  </span>{/if}
              </span>
              <select
                class="settingSelect"
                aria-label={`${effect.name} mode`}
                onchange={(e) => {
                  const value = Number(e.currentTarget.value);
                  ree.editEffect(effect.key, (s) => (s.mode = value));
                }}
              >
                {#each rs.EFFECT_MODES as [name], k}<option
                    value={String(k)}
                    selected={k === mode}
                  >
                    {name}
                  </option>{/each}
              </select>
            </div>
            {#if setting && mode === CUSTOM}
              <div class="rsSettings">
                <VisibilityRows
                  {rs}
                  visibility={setting.visibility}
                  what="Simple: where the effect shows; Advanced: the one Unity layer it is drawn on."
                  edit={(change) =>
                    ree.editEffect(effect.key, (s) => change(s.visibility))}
                />
              </div>
            {/if}
          {/each}
        </div>
      {/if}
    </div>
  {/each}
  <div class="rsCategory rsLocal">
    <div class="rsCatHead"><span class="rsCatName">Local presets</span></div>
    <p class="hint">{rs.LOCAL_HINT}</p>
    <div class="rsBar">
      <button
        type="button"
        class="settingButton"
        disabled={ree.localLoading}
        title="Load a .reesaber or .json preset from this device."
        onclick={() => fileInput?.click()}
      >
        <Icon name="folder-open" />Load from a file
      </button>
      <input
        bind:this={fileInput}
        type="file"
        accept=".reesaber,.json"
        hidden
        onchange={(e) => {
          const input = e.currentTarget;
          const file = input.files && input.files[0];
          input.value = "";
          if (file) ree.loadLocalFile(file);
        }}
      />
    </div>
    <form class="rsBar" onsubmit={loadUrl}>
      <input
        class="rsSearch"
        type="url"
        inputmode="url"
        placeholder="https://.../preset.reesaber"
        aria-label="A preset's link"
        disabled={ree.localLoading}
        bind:value={urlText}
      />
      <button
        type="submit"
        class="settingButton"
        disabled={ree.localLoading || !urlText.trim()}
        title="Load a .reesaber or .json preset from a link. The link's site must let other sites read it (CORS)."
      >
        <Icon name="globe" />Load from a URL
      </button>
    </form>
    {#if ree.localLoading}
      <p class="hint" role="status">Loading...</p>
    {:else if ree.localMessage.text}
      <p class={["hint", ree.localMessage.error && "error"]} role="status">
        {ree.localMessage.text}
      </p>
    {/if}
  </div>
  <div class="buttonRow">
    <button
      type="button"
      class="settingButton"
      title={notice ??
        "Copy a link that shows your setup to anyone opening it."}
      disabled={!!notice}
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
