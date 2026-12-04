const params = new URLSearchParams(location.search);
if (params.get('compositor') === '1' || params.get('multiview') === '1') {
	location.replace(new URL('./compositor.html' + location.search + location.hash, location.href));
} else if (params.has('config')) {
	try {
		const {fetchConfig} = await import('./embed.js');
		const config = await fetchConfig(params.get('config'), location.href);
		if (config.compositor) location.replace(new URL('./compositor.html' + location.search + location.hash, location.href));
		else await import('./main.js');
	} catch (error) {
		const box = document.getElementById('error');
		box.textContent = String(error.message || error);
		box.style.display = 'flex';
	}
} else await import('./main.js');
