<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import type { MapEdit } from "./map-edit.svelte.ts";

  let { edit }: { edit: MapEdit } = $props();
</script>

<a
  id="mapEdit"
  class="barButton"
  href={edit.href}
  hidden={!edit.shown}
  title="Edit this map in the map editor, at this difficulty and time"
  aria-label="Edit this map"
  onpointerdown={() => edit.refresh()}
  onfocus={() => edit.refresh()}
  onpointerenter={() => edit.refresh()}
  onclick={(event) => edit.click(event)}
>
  <Icon name="pen" />
</a>
