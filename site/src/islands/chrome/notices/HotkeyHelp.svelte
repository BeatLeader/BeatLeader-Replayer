<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import { setIcons, type IconPaths } from "#lib/icons.ts";
  import { HELP_SECTIONS } from "./help-sections.ts";
  import type { HotkeyHelp } from "./hotkey-help.svelte.ts";

  interface Props {
    help: HotkeyHelp;
    icons: IconPaths;
  }

  let { help, icons }: Props = $props();

  setIcons(() => icons);
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div
  class="hotkey-help-overlay"
  class:visible={help.visible}
  class:hidden={!help.visible}
  onclick={(event) => event.target === event.currentTarget && help.hide()}
>
  <div class="hotkey-help-content">
    <div class="hotkey-help-header">
      <h1><Icon name="keyboard" /> Keyboard Shortcuts</h1>
      <button
        class="hotkey-help-close"
        title="Close (F2 or ESC)"
        onclick={() => help.hide()}
      >
        <Icon name="times" />
      </button>
    </div>
    <div class="hotkey-help-sections">
      {#each HELP_SECTIONS as section (section.title)}<div
          class="hotkey-help-section"
        >
          <h2><Icon name={section.icon} /> {section.title}</h2>
          <table class="hotkey-help-table">
            <tbody>
              {#each section.hotkeys as [keys, action] (action)}<tr>
                  <td class="hotkey-keys">
                    {#each keys as key, i (i)}{#if i}{" / "}{/if}<kbd>
                        {key}
                      </kbd>{/each}
                  </td><td class="hotkey-action">{action}</td>
                </tr>{/each}
            </tbody>
          </table>
        </div>{/each}
    </div>
    <div class="hotkey-help-footer">
      <p>
        <Icon name="info-circle" /> Press <kbd>F2</kbd> or <kbd>ESC</kbd> to close
      </p>
    </div>
  </div>
</div>
