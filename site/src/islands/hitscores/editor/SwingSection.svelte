<script lang="ts">
  import type { EditSession } from "./session.svelte.ts";

  interface Props {
    session: EditSession;
  }

  let { session }: Props = $props();

  const SWITCHES: [key: string, on: boolean, label: string, title: string][] = [
    [
      "doIntermediateUpdates",
      true,
      "Update the text as the swing goes on",
      "HSV doIntermediateUpdates: off, the text stays as it first showed until the rating ends",
    ],
    [
      "assumeMaxPostSwing",
      false,
      "Count the after-cut points as full at first",
      "HSV assumeMaxPostSwing: the first text counts 30 after-cut points",
    ],
  ];
</script>

<div class="hsvSection">
  <h4>While the after-cut swing is rated</h4>
  {#each SWITCHES as [key, on, label, title]}
    <div class="row" {title}>
      <span class="rowLabel">{label}</span><label class="switch">
        <input
          type="checkbox"
          checked={(session.json[key] as boolean | undefined) ?? on}
          disabled={session.readOnly}
          onchange={(e) => {
            session.json[key] = e.currentTarget.checked;
            session.commit();
          }}
        /><span class="slider"></span>
      </label>
    </div>
  {/each}
</div>
