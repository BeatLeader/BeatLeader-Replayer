<svelte:options runes={true} />

<script lang="ts">
	import {setIcons, type IconPaths} from '#lib/icons.ts';
	import SettingsPanes from './SettingsPanes.svelte';
	import SettingsTabs from './SettingsTabs.svelte';
	import {usePanel} from './settings-panel.svelte.ts';

	let {icons}: {icons: IconPaths} = $props();

	setIcons(() => icons);
	const panel = usePanel();

	function click(event: MouseEvent) {
		const link = (event.target as Element).closest<HTMLElement>('[data-goto]');
		if (link?.dataset.goto) panel.goto(link.dataset.goto);
		else panel.toggleRow(event);
	}
</script>

<svelte:window onpointerup={() => panel.peek && panel.peekEnd()} onpointercancel={() => panel.peek && panel.peekEnd()} />

<SettingsTabs />
<!-- it takes its rows' events: the links between tabs, a click on a switch row, the camera peek -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
	class="tab-content"
	bind:this={panel.content}
	oninputcapture={event => panel.write(event)}
	onchangecapture={event => panel.write(event)}
	onclick={click}
	ondblclick={event => panel.resetRange(event)}
	onpointerdown={event => panel.peekPointer(event)}
	onkeydown={event => panel.peekKey(event)}
	onpointerover={event => panel.peekHover(event)}
	onpointerleave={() => panel.peekLeave()}
	onscroll={() => panel.scrolled()}
>
	<SettingsPanes />
</div>
{#if panel.mounted}
	<div class={['panelToast', panel.toastShown && 'shown']} role="status">
		{#if panel.toast}
			<span>{panel.toast.text}</span>
			<button type="button" class="settingButton" onclick={() => panel.undo()}>Undo</button>
		{/if}
	</div>
{/if}
