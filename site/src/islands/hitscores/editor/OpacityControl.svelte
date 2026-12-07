<script lang="ts">
	import {opacityOf, withOpacity, type HsvItem} from '../../../app/hsv-edit.ts';
	import type {EditSession} from './session.svelte.ts';

	// A text's opacity: an <alpha> tag at its start (the effects' fade replaces the colour's 4th value).
	let {session, item}: {session: EditSession; item: HsvItem} = $props();

	const value = $derived(opacityOf(item.text ?? ''));

	function set(v: number) {
		item.text = withOpacity(item.text ?? '', v);
		session.commit();
	}
</script>

<label class="hsvOpacity" title="How opaque the text is (an <alpha> tag at its start)"
	>opacity<input type="range" min="0" max="255" step="1" {value} disabled={session.ro} oninput={e => set(Number(e.currentTarget.value))} /><output class="rowValue"
		>{Math.round((value / 255) * 100)}%</output
	></label
>
