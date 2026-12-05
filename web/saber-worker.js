// Uploaded bundles stay in this worker. Models and shaders use the ordinary Vivify converter; scripts never run.
import init, {convert_saber} from './pkg-vivify/bsr_vivify_web.js';

self.onmessage = async ({data}) => {
	try {
		await init();
		const pack = convert_saber(new Uint8Array(data));
		self.postMessage({pack: pack.buffer}, [pack.buffer]);
	} catch (error) {
		self.postMessage({error: String(error.message || error)});
	}
};
