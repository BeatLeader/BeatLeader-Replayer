const params = new URLSearchParams(location.search);
if (params.get('compositor') === '1' || params.get('multiview') === '1') {
	location.replace(new URL('./compositor.html' + location.search + location.hash, location.href));
} else if (params.has('config')) {
	const {startupConfig} = await import('./embed.js');
	const config = await startupConfig(params.get('config'), location.href).catch(() => null);
	if (config?.compositor) location.replace(new URL('./compositor.html' + location.search + location.hash, location.href));
	else await import('./main.js');
} else await import('./main.js');
