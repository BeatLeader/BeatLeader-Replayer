<!-- The page's markup, whitespace included: web/'s scripts look elements up in it. The script follows the options on
     their line, so it adds no line break to the page. -->
<svelte:options preserveWhitespace={true} />

<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import { setIcons } from "#lib/icons.ts";
  import icons from "../../../shared/icons.json";
  import type { PageProps } from "./$types";

  let { data }: PageProps = $props();

  setIcons(() => icons);
</script>

<!-- Every setting input's id is its settings.ts key (each island binds its own). -->
<div id="stage">
  <canvas id="view"></canvas>
  <div id="hudLayer"></div>
  <!-- the side views' fullscreen buttons: src/app/settings/viewer.ts mounts them here -->
</div>
<div id="hud"></div>
<div id="loading"></div>
<!-- Skip intro, the top left corner and the bar (src/islands/chrome) -->
<div id="chromeBar" class="chromeRoot">{@html data.chromeBar}</div>

<div id="settingsContainer" class="panel" role="dialog" aria-label="Settings">
  <div class="panelHeader">
    <span class="panelTitle">Settings</span>
    <button id="settingsClose" class="iconButton" title="Close"
      ><Icon name="xmark" /></button
    >
  </div>
  <!-- a map's settings request: src/app/settings/map-settings.ts mounts its banner here -->
  <div class="tab-container">{@html data.settingsPanel}</div>
</div>

<div id="playlistPanel">
  {@html data.playlistPanel}
</div>
<div id="playlistPicker">
  {@html data.playlistPicker}
</div>

<!-- the random replay at a replay's end and the context menu (src/islands/chrome) -->
<div id="chromeMenus" class="chromeRoot">{@html data.chromeMenus}</div>

<div id="startPage">
  {@html data.startPage}
</div>
<div id="drop">Drop a .bsor (and its map .zip), or a map .zip alone</div>
<div id="error"></div>
