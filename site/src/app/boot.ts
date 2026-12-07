// The body's last script: the compositor page for ?compositor=1 (and an embedder's configuration naming one), else the
// page (./main.ts).
const params = new URLSearchParams(location.search);
const compositor = () => location.replace(new URL('./compositor.html' + location.search + location.hash, location.href));
if (params.get('compositor') === '1' || params.get('multiview') === '1') {
	compositor();
} else if (params.has('config')) {
	const {startupConfig} = await import('./embed.ts');
	const config = await startupConfig(params.get('config')!, location.href).catch(() => null);
	if (config?.compositor) compositor();
	else await import('./main.ts');
} else await import('./main.ts');

export {};
