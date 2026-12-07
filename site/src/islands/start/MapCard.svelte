<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import Cover from "./Cover.svelte";
  import { attributeText, type MapItem } from "./trending.ts";

  interface Props {
    map: MapItem;
    compact: (value: unknown) => string;
    difficulties: (count: number) => string;
    onclick: (event: MouseEvent) => void;
  }

  let { map, compact, difficulties, onclick }: Props = $props();
</script>

<a
  class="startItem"
  role="listitem"
  href="?hash={encodeURIComponent(String(map.hash))}"
  data-kind="map"
  data-hash={attributeText(map.hash)}
  {onclick}
>
  <Cover url={map.cover} />
  <span class="startText">
    <span class="startSong">{map.song}</span>
    <span class="startSub">{map.mapper}</span>
    <span class="startSub">{difficulties(map.difficulties)}</span>
  </span>
  <span class="startStat" title="{attributeText(map.plays)} plays this week">
    <Icon name="play" />{compact(map.plays)}
  </span>
</a>
