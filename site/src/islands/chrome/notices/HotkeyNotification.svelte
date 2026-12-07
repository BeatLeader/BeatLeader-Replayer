<script lang="ts">
  import Icon from "#lib/Icon.svelte";
  import { setIcons, type IconPaths } from "#lib/icons.ts";
  import type { HotkeyNotification } from "./notification.svelte.ts";

  interface Props {
    notification: HotkeyNotification;
    icons: IconPaths;
  }

  let { notification, icons }: Props = $props();

  setIcons(() => icons);
</script>

<div
  class="hotkey-notification"
  class:visible={notification.visible}
  class:hidden={!notification.visible}
  class:withNote={!!notification.note}
  class:withLink={!!notification.link}
>
  <div class="hotkey-icon">
    {#if icons[notification.icon]}<Icon name={notification.icon} />{/if}
  </div>
  <div class="hotkey-text">
    {notification.text}{#if notification.link}{" "}<a
        href={notification.link.href}
        target="_blank"
        rel="noopener"
      >
        {notification.link.text}
      </a>{/if}
  </div>
  <div class="hotkey-note">
    {#if notification.note}{notification.note}{:else}<kbd>F2</kbd> for info{/if}
  </div>
</div>
