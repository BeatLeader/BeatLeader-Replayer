<script lang="ts">
  import { pageModels } from "../custom-model-views.svelte.ts";
  import type { Special } from "../panel.ts";
  import Row from "../items/Row.svelte";
  import { usePanel } from "../context.ts";

  interface Props {
    item: Extract<Special, { special: "customModel" }>;
  }

  let { item }: Props = $props();

  const panel = usePanel();
  const [file, use] = $derived(panel.specialRows(item));
  const labelId = $derived(panel.mounted ? panel.row(use).labelId : undefined);
  // the page's selection once the island is in; the first paint shows the default
  const model = $derived(panel.mounted ? pageModels[item.kind] : undefined);
  let input = $state<HTMLInputElement>();

  function picked() {
    const chosen = input?.files?.[0];
    if (input) input.value = "";
    if (chosen) model?.upload(chosen);
  }
</script>

<div id="customModel-{item.kind}" class="customModel">
  <h3>Custom {item.kind}s</h3>
  <Row item={file}>
    <button type="button" class="settingButton" onclick={() => input?.click()}>
      Upload {item.kind}
    </button>
    <input
      type="file"
      accept={item.accept}
      hidden
      bind:this={input}
      onchange={picked}
    />
  </Row>
  <Row item={use}>
    <label class="switch">
      <input
        type="checkbox"
        aria-label="Use uploaded {item.kind}s"
        aria-labelledby={labelId}
        checked={model?.enabled ?? false}
        onchange={(event) => model?.setEnabled(event.currentTarget.checked)}
      /><span class="slider"></span>
    </label>
  </Row>
  <p
    id="customModel-{item.kind}-status"
    class="hint"
    role="status"
    aria-live="polite"
    data-error={model ? String(model.failed) : undefined}
  >
    {model?.status ?? `Using the default ${item.kind}s.`}
  </p>
  <p class="hint">{item.text}</p>
</div>
