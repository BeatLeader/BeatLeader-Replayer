<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import CardBadge from "./CardBadge.svelte";
  import type { Player } from "./info-types.ts";
  import type { Info } from "./info.svelte.ts";

  interface Props {
    info: Info;
    player: Player;
  }

  let { info, player }: Props = $props();

  const link = $derived(info.playerLink());
  const ranks = $derived(info.playerRanks());
  const badges = $derived(info.playerBadges());
  const stats = $derived(info.playerStats());
  const lines = $derived(info.playerLines());
</script>

<div class="cardHead">
  {#if player.avatar}<img class="round" src={player.avatar} alt="" />{/if}
  <div>
    <div class="cardTitle">
      {#if link}<a href={link} target="_blank" rel="noopener" data-site>
          {player.name}
        </a>{:else}{player.name}{/if}
    </div>
    <div class="cardSub">
      {#if player.country}<img
          class="flag"
          src="assets/flags/{player.country.toLowerCase()}.png"
          alt=""
        />{" "}{player.country}{/if}{#each ranks as rank, i (i)}{#if i || player.country}{" · "}{/if}{rank}{/each}
    </div>
    {#if badges.length}<div class="cardBadges">
        {#each badges as badge, i (i)}<CardBadge {badge} />{/each}
      </div>{/if}
  </div>
</div>
{#if stats.length}
  <div class="stats">
    {#each stats as stat (stat.label)}<div class="stat {stat.class}">
        <b>{stat.value}</b><span>{stat.label}</span>
      </div>{/each}
  </div>
{/if}
{#if lines.length}
  <div class="cardLines">
    {#each lines as line, i (i)}<div>
        {line.text}{#if line.bold}<b>{line.bold}</b>{/if}
      </div>{/each}
  </div>
{/if}
{#if link}
  <div class="cardLinks">
    <a href={link} target="_blank" rel="noopener" data-site>
      <Icon name="user" /> Profile
    </a>
  </div>
{/if}
