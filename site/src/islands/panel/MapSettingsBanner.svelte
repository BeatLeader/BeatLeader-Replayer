<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import { setIcons, type IconPaths } from "#lib/icons.ts";
  import type { MapSettings } from "../../app/settings/map-settings.ts";

  interface Props {
    settings: MapSettings;
    icons: IconPaths;
  }

  let { settings, icons }: Props = $props();

  setIcons(() => icons);
  const banner = $derived(settings.banner);
</script>

<div
  id="mapSettingsBanner"
  class={["mapSettingsBanner", banner.applied && "applied"]}
  role="status"
  hidden={!banner.shown}
>
  <div class="mapSettingsHead">
    <Icon name="sliders-h" />
    <div class="mapSettingsText">
      <b id="mapSettingsTitle">{banner.title}</b>
      <span id="mapSettingsDetail">{banner.detail}</span>
    </div>
    <button
      type="button"
      id="mapSettingsToggle"
      class="settingButton"
      hidden={!banner.toggleShown}
      title={banner.applied
        ? "Your own settings for this replay (the next one asks again)"
        : "The map's settings for this replay"}
      onclick={() => settings.toggle()}
    >
      {banner.applied ? "Revert" : "Apply"}
    </button>
  </div>
  <details id="mapSettingsMore" hidden={!banner.lines.length}>
    <summary>Details</summary>
    <ul id="mapSettingsList">
      {#each banner.lines as line, i (i)}
        <li class={line.kind || undefined} title={line.title || undefined}>
          <span>{line.label}</span><span class="mapSettingsValue">
            {line.value}
          </span>
        </li>
      {/each}
    </ul>
  </details>
</div>
