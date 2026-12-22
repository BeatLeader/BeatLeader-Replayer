<script lang="ts">
  import type { ColorSchemeDoc, InfoDoc, Rgba, SaveFormat } from "../state/model.ts";

  let {
    info,
    format,
    onPatch,
    onClose,
  }: {
    info: InfoDoc;
    format: SaveFormat;
    onPatch: (change: (info: InfoDoc) => void) => void;
    onClose: () => void;
  } = $props();

  type ColorKey =
    | "saberA"
    | "saberB"
    | "obstacles"
    | "environment0"
    | "environment1"
    | "environment0Boost"
    | "environment1Boost";

  const COLOR_FIELDS: [ColorKey, string][] = [
    ["saberA", "Left saber"],
    ["saberB", "Right saber"],
    ["obstacles", "Obstacles"],
    ["environment0", "Light 0"],
    ["environment1", "Light 1"],
    ["environment0Boost", "Boost light 0"],
    ["environment1Boost", "Boost light 1"],
  ];

  const rgbaToHex = (c?: Rgba): string => {
    if (!c) return "#ffffff";
    const h = (v: number) =>
      Math.round(Math.max(0, Math.min(1, v)) * 255)
        .toString(16)
        .padStart(2, "0");
    return `#${h(c.r)}${h(c.g)}${h(c.b)}`;
  };

  const hexToRgb = (hex: string, a = 1): Rgba => {
    const m = hex.trim().match(/^#?([0-9a-f]{6})$/i);
    if (!m) return { r: 1, g: 1, b: 1, a };
    const v = parseInt(m[1], 16);
    return {
      r: +(((v >> 16) & 255) / 255).toFixed(4),
      g: +(((v >> 8) & 255) / 255).toFixed(4),
      b: +((v & 255) / 255).toFixed(4),
      a,
    };
  };

  const defaultScheme = (index: number): ColorSchemeDoc => ({
    name: `Scheme ${index + 1}`,
    useOverride: true,
    overrideNotes: true,
    overrideLights: true,
    saberA: { r: 0.7843, g: 0.0784, b: 0.0784, a: 1 },
    saberB: { r: 0.1569, g: 0.5569, b: 0.8235, a: 1 },
    obstacles: { r: 1, g: 0.1882, b: 0.1882, a: 1 },
    environment0: { r: 0.7843, g: 0.0784, b: 0.0784, a: 1 },
    environment1: { r: 0.1569, g: 0.5569, b: 0.8235, a: 1 },
    environment0Boost: { r: 1, g: 0.1882, b: 0.1882, a: 1 },
    environment1Boost: { r: 0.25, g: 0.65, b: 1, a: 1 },
  });

  function addScheme() {
    onPatch((i) => {
      i.colorSchemes.push(defaultScheme(i.colorSchemes.length));
    });
  }

  function removeScheme(idx: number) {
    onPatch((i) => {
      i.colorSchemes.splice(idx, 1);
      for (const set of i.sets) {
        for (const d of set.difficulties) {
          if (d.colorScheme === undefined) continue;
          if (d.colorScheme === idx) delete d.colorScheme;
          else if (d.colorScheme > idx) d.colorScheme -= 1;
        }
      }
    });
  }

  function setColor(idx: number, key: ColorKey, hex: string) {
    onPatch((i) => {
      const cur = i.colorSchemes[idx]?.[key];
      if (!i.colorSchemes[idx]) return;
      i.colorSchemes[idx][key] = hexToRgb(hex, cur?.a ?? 1);
    });
  }

  function setOptionalWhite(
    idx: number,
    key: "environmentW" | "environmentWBoost",
    hex: string | null,
  ) {
    onPatch((i) => {
      const s = i.colorSchemes[idx];
      if (!s) return;
      if (hex === null) delete s[key];
      else s[key] = hexToRgb(hex, s[key]?.a ?? 1);
    });
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="schemesBackdrop"
  onclick={(e) => {
    if (e.target === e.currentTarget) onClose();
  }}
>
  <div
    class="schemesModal"
    role="dialog"
    aria-modal="true"
    aria-label="Color schemes"
    tabindex="-1"
    onkeydown={(e) => {
      if (e.key === "Escape") onClose();
    }}
  >
    <div class="schemesHeader">
      <h2>Color schemes</h2>
      <div class="schemesHeaderActions">
        <button type="button" class="settingButton" onclick={addScheme}>
          Add scheme
        </button>
        <button type="button" class="settingButton" onclick={onClose}>
          Close
        </button>
      </div>
    </div>

    <div class="schemesBody">
      {#if !info.colorSchemes.length}
        <p class="schemesEmpty">No custom color schemes.</p>
      {:else}
        {#each info.colorSchemes as scheme, idx (idx)}
          <div class="schemeCard">
            <div class="schemeTop">
              <input
                class="settingField schemeName"
                type="text"
                value={scheme.name}
                aria-label="Scheme name"
                onchange={(e) =>
                  onPatch((i) => {
                    i.colorSchemes[idx].name = (
                      e.currentTarget as HTMLInputElement
                    ).value;
                  })}
              />
              <button
                type="button"
                class="settingButton"
                class:on={scheme.useOverride}
                onclick={() =>
                  onPatch((i) => {
                    i.colorSchemes[idx].useOverride =
                      !i.colorSchemes[idx].useOverride;
                  })}
              >
                Override
              </button>
              <button
                type="button"
                class="settingButton"
                class:on={scheme.overrideNotes ?? true}
                onclick={() =>
                  onPatch((i) => {
                    i.colorSchemes[idx].overrideNotes = !(
                      i.colorSchemes[idx].overrideNotes ?? true
                    );
                  })}
              >
                Notes
              </button>
              <button
                type="button"
                class="settingButton"
                class:on={scheme.overrideLights ?? true}
                onclick={() =>
                  onPatch((i) => {
                    i.colorSchemes[idx].overrideLights = !(
                      i.colorSchemes[idx].overrideLights ?? true
                    );
                  })}
              >
                Lights
              </button>
              <button
                type="button"
                class="settingButton danger"
                onclick={() => removeScheme(idx)}
              >
                Delete
              </button>
            </div>

            <div class="schemeColors">
              {#each COLOR_FIELDS as [key, label] (key)}
                <label class="schemeColorItem">
                  <span>{label}</span>
                  <span class="schemeColorInput">
                    <input
                      type="color"
                      value={rgbaToHex(scheme[key])}
                      oninput={(e) =>
                        setColor(
                          idx,
                          key,
                          (e.currentTarget as HTMLInputElement).value,
                        )}
                    />
                    <code>{rgbaToHex(scheme[key]).toUpperCase()}</code>
                  </span>
                </label>
              {/each}

              {#if format !== "v4"}
                {#each [["environmentW", "Light W"], ["environmentWBoost", "Boost W"]] as const as [wKey, wLabel] (wKey)}
                  <div class="schemeColorItem">
                    <span>{wLabel}</span>
                    {#if scheme[wKey]}
                      <span class="schemeColorInput">
                        <input
                          type="color"
                          value={rgbaToHex(scheme[wKey])}
                          oninput={(e) =>
                            setOptionalWhite(
                              idx,
                              wKey,
                              (e.currentTarget as HTMLInputElement).value,
                            )}
                        />
                        <button
                          type="button"
                          class="settingButton schemeClearBtn"
                          onclick={() => setOptionalWhite(idx, wKey, null)}
                        >
                          Clear
                        </button>
                      </span>
                    {:else}
                      <button
                        type="button"
                        class="settingButton schemeClearBtn"
                        onclick={() => setOptionalWhite(idx, wKey, "#ffffff")}
                      >
                        Set
                      </button>
                    {/if}
                  </div>
                {/each}
              {/if}
            </div>
          </div>
        {/each}
      {/if}
    </div>
  </div>
</div>
