<script lang="ts">
  interface Props {
    plain: boolean;
    value: string;
    focus: boolean;
    oninput: (text: string) => void;
    onremove: () => void;
  }

  // A selection's text field: made for one selection, its typing replaces the selected parts (`oninput`).
  let { plain, value, focus, oninput, onremove }: Props = $props();

  let input = $state<HTMLInputElement>();

  $effect(() => {
    const field = input;
    if (!focus || !field) return;
    requestAnimationFrame(() => {
      field.focus();
      field.select();
    });
  });
</script>

<span
  class="hsvCell"
  title={plain
    ? undefined
    : "HitScoreVisualizer’s format text of the selection: %s, %c, %d ... for the score’s parts, <size=150%> ... for styles"}
>
  {plain ? "Text" : "Format text"}
</span><input
  type="text"
  class="hsvText"
  {value}
  spellcheck="false"
  aria-label={plain ? "The selected text" : "The selected parts as format text"}
  bind:this={input}
  oninput={(e) => oninput(e.currentTarget.value)}
/><button
  class="settingButton"
  title="Remove the selected parts (a style takes its end with it)"
  onclick={onremove}
>
  Remove
</button>
