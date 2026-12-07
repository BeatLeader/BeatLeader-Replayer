<script lang="ts">
  import { assetUrl } from "#lib/asset-url.ts";
  import Icon from "#lib/Icon.svelte";
  import CardBadge from "./CardBadge.svelte";
  import type { Info } from "./info.svelte.ts";

  interface Props {
    info: Info;
  }

  let { info }: Props = $props();

  const BEATLEADER_LOGO = "assets/logos/beatleader.svg";
  const BEATSAVER_LOGO = "assets/logos/beatsaver.png";

  const song = $derived(info.song);
  const link = $derived(info.songLink());
  const stats = $derived(info.mapStats());
  const sub = $derived([song.subName, song.author].filter(Boolean).join(" · "));
</script>

<div class="cardHead">
  {#if song.cover}<img src={song.cover} alt="" />{/if}
  <div>
    <div class="cardTitle">
      {#if link}<a
          href={link.href}
          target="_blank"
          rel="noopener"
          data-site={link.site ? "" : undefined}
        >
          {song.name}
        </a>{:else}{song.name}{/if}
    </div>
    <div class="cardSub">{sub}</div>
    <div class="cardBadges">
      {#each info.mapTypes() as type (type.bit)}<span
          class="mapType"
          style="border-color:{type.fg};background-color:{type.bg}"
          title="{type.name}: {type.title}"
        >
          <img src="assets/maptypes/{type.file}" alt={type.name} />
        </span>{/each}{#each info.songBadges() as badge, i (i)}<CardBadge
          {badge}
        />{/each}
    </div>
  </div>
</div>
{#if stats.length}
  <div class="mapStats">
    {#each stats as line, i (i)}<div class="mapStat">
        {#if "fa" in line.icon}<Icon name={line.icon.fa} />{:else}<span
            class="statIcon"
            style="--icon:url('{assetUrl(
              `assets/maptypes/${line.icon.file}`,
            )}')"
          ></span>{/if}{#each line.parts as part, j (j)}{#if j}<span
              class="sep"
            >
              |
            </span>{/if}<span title={part.title || undefined}>
            {#if part.after}<b>{part.value}</b>
              {part.label}{:else}{part.label}<b>{part.value}</b>{/if}
          </span>{/each}
      </div>{/each}
  </div>
{/if}
{#if song.mapper}
  <div class="cardLines"><div>Mapped by <b>{song.mapper}</b></div></div>
{/if}
{#if info.leaderboardUrl || info.beatsaverUrl}
  <div class="cardLinks">
    {#if info.leaderboardUrl}<a
        href={info.leaderboardUrl}
        target="_blank"
        rel="noopener"
        data-site
      >
        <img class="linkLogo" src={BEATLEADER_LOGO} alt="" /> Leaderboard
      </a>{/if}{#if info.beatsaverUrl}<a
        href={info.beatsaverUrl}
        target="_blank"
        rel="noopener"
      >
        <img class="linkLogo" src={BEATSAVER_LOGO} alt="" /> BeatSaver
      </a>{/if}
  </div>
{/if}
