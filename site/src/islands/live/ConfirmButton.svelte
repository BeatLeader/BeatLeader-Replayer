<script lang="ts">
	// A button that asks `sure` first.
	let {class: className, label, sure, disabled = false, onsure}: {class: string; label: string; sure: string; disabled?: boolean; onsure: () => void} = $props();

	let asked = $state(false);
</script>

<button type="button" class={className} {disabled} data-sure={asked ? '1' : undefined} onclick={() => (asked ? onsure() : (asked = true))}>{asked ? sure : label}</button>
