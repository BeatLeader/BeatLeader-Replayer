<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import { isLocalId } from "../../app/reesabers/ids.ts";
  import type { Group } from "../../app/reesabers/types.ts";
  import type { ReeSabers } from "../../app/reesabers/reesabers.svelte.ts";
  import GroupSettings from "./GroupSettings.svelte";

  interface Props {
    ree: ReeSabers;
    group: Group;
    listKey: string;
    index: number;
  }

  // A group of a list: its preset and file, moved up, its settings, removed.
  let { ree, group, listKey, index }: Props = $props();

  const preset = $derived(ree.presets.get(group.presetId));
  const file = $derived(
    preset && preset.files.find((f) => f.id === group.fileId),
  );
  const id = $derived(`${listKey}:${index}`);
  const open = $derived(ree.openGroup === id);
  const local = $derived(isLocalId(group.presetId));
  const sub = $derived(
    local && !preset
      ? "Not on this device any more"
      : ree.missing.has(group.presetId)
        ? "Not on the portal any more"
        : [
            file ? file.name : `file ${group.fileId}`,
            local
              ? ree.rs!.localOrigin(preset!)
              : preset && preset.author
                ? `by ${preset.author}`
                : null,
          ]
            .filter(Boolean)
            .join(" · "),
  );

  function moveUp() {
    ree.openGroup = null;
    ree.editList(listKey, (l) => l.splice(index - 1, 0, l.splice(index, 1)[0]));
  }

  function remove() {
    ree.openGroup = null;
    ree.editList(listKey, (l) => l.splice(index, 1));
  }
</script>

{#snippet row()}
  <div class={["rsGroup", open && "open"]}>
    {#if preset && preset.cover}<img
        class="rsCover"
        src={preset.cover}
        alt=""
        loading="lazy"
      />{:else}<span class="rsCover rsNoCover">
        <Icon
          name={!local
            ? "wand-sparkles"
            : file && file.link
              ? "globe"
              : "folder-open"}
        />
      </span>{/if}
    <div class="rsGroupText">
      <div class="rsGroupName">
        {preset
          ? preset.name
          : local
            ? "Local preset"
            : `Preset ${group.presetId}`}
      </div>
      <div class="rsGroupSub">{sub}</div>
    </div>
    <button
      type="button"
      class="iconButton rsIconButton"
      title="Move up (groups draw in this order)"
      aria-label="Move up (groups draw in this order)"
      disabled={index === 0}
      onclick={moveUp}
    >
      <Icon name="arrow-up" />
    </button>
    <button
      type="button"
      class="iconButton rsIconButton"
      title={open ? "Hide settings" : "Settings"}
      aria-label={open ? "Hide settings" : "Settings"}
      onclick={() => (ree.openGroup = open ? null : id)}
    >
      <Icon name="gear" />
    </button>
    <button
      type="button"
      class="iconButton rsIconButton"
      title="Remove"
      aria-label="Remove"
      onclick={remove}
    >
      <Icon name="xmark" />
    </button>
  </div>
{/snippet}

{#if open}
  <div>
    {@render row()}
    <GroupSettings {ree} {listKey} {index} {preset} />
  </div>
{:else}
  {@render row()}
{/if}
