<script lang="ts">
  import {
    FLAG_NAMES,
    type Cut,
    type CutReport,
  } from "../../app/anticheat/cuts.ts";
  import { clock, degrees, gapText, millimetres, placeOf } from "./format.ts";

  interface Props {
    cut: Cut;
    report: CutReport;
  }

  let { cut, report }: Props = $props();

  type Fact = { label: string; value: string; bad?: boolean; title?: string };

  const facts = $derived.by((): Fact[] => {
    const out: Fact[] = [];
    const { blade, cut: recorded, flags } = cut;
    if (blade) {
      out.push({
        label: "Blade and box",
        value: gapText(cut),
        bad: flags.includes("outside"),
        title: `Up to ${millimetres(blade.limit)} apart can come from the recording itself`,
      });
      if (blade.direction !== null)
        out.push({
          label: "Off the arrow",
          value: `${degrees(Math.abs(blade.direction))} of ${report.rules.directionTolerance}°`,
          bad: flags.includes("direction"),
        });
      if (blade.direction !== null && recorded && report.placement.contradicted)
        out.push({
          label: "Angle in the file",
          value: degrees(Math.abs(recorded.deviation)),
          title: "What the file says the swing was off the arrow",
        });
    }
    if (recorded) {
      out.push(
        {
          label: "Saber speed",
          value: `${recorded.speed.toFixed(1)} m/s`,
          bad: flags.includes("slow"),
        },
        {
          label: "From the center",
          value: millimetres(Math.abs(recorded.distance)),
        },
        {
          label: "Timing",
          value: `${Math.abs(recorded.timing * 1000).toFixed(1)} ms ${recorded.timing >= 0 ? "early" : "late"}`,
        },
        {
          label: "Swing before / after",
          value: `${Math.round(recorded.before * 100)}% / ${Math.round(recorded.after * 100)}%`,
        },
      );
    }
    if (blade?.placeError != null && blade.placeError >= 0.1)
      out.push({
        label: "Note's place off by",
        value: millimetres(blade.placeError),
        title: "Between where the map puts the note and where the game cut it",
      });
    return out;
  });
</script>

<div class="inspectDetail">
  <p class="inspectDetailHead">
    <b>{clock(cut.time)}</b>
    <span>{placeOf(cut)}</span>
  </p>
  {#if cut.flags.length}
    <p class="inspectFlags">
      {cut.flags.map((flag) => FLAG_NAMES[flag]).join(" · ")}
    </p>
  {/if}
  <dl>
    {#each facts as fact (fact.label)}
      <div title={fact.title}>
        <dt>{fact.label}</dt>
        <dd class:bad={fact.bad}>{fact.value}</dd>
      </div>
    {/each}
  </dl>
</div>
