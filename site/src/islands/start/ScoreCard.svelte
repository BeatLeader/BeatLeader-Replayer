<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import Cover from "./Cover.svelte";
  import { attributeText, type ScoreItem } from "./trending.ts";

  interface Props {
    score: ScoreItem;
    difficultyName: (difficulty: string | undefined) => string;
    compact: (value: unknown) => string;
    accuracy: (accuracy: number | undefined) => string;
    onclick: (event: MouseEvent) => void;
  }

  let {
    score,
    difficultyName,
    compact,
    accuracy: accuracyText,
    onclick,
  }: Props = $props();

  const accuracy = $derived(accuracyText(score.accuracy));
</script>

<a
  class="startItem"
  role="listitem"
  href="?scoreId={encodeURIComponent(String(score.id))}"
  data-kind="score"
  data-id={attributeText(score.id)}
  {onclick}
>
  <Cover url={score.cover} />
  <span class="startText">
    <span class="startSong">{score.song}</span>
    <span class="startSub">
      {#if score.mapper}
        {`${score.mapper} · `}
      {/if}
      <span class="diffBadge" data-diff={attributeText(score.difficulty)}>
        {difficultyName(score.difficulty)}
      </span>
      {#if score.mode && score.mode !== "Standard"}
        <span class="startMode">{score.mode}</span>
      {/if}
    </span>
    <span class="startPlayer">
      {#if score.avatar}
        <img
          class="startAvatar"
          src={score.avatar}
          alt=""
          loading="lazy"
          decoding="async"
        />
      {/if}
      <span class="startName">{score.player}</span>
      <span class="startAcc">{accuracy}</span>
    </span>
  </span>
  <span class="startStat" title="{attributeText(score.views)} views">
    <Icon name="eye" />{compact(score.views)}
  </span>
</a>
