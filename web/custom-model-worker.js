// Uploaded bundles stay in this worker. Models and shaders use the ordinary Vivify converter; scripts never run.
import init, {convert_custom} from './pkg-vivify/bsr_vivify_web.js';

self.onmessage = async ({data}) => {
	try {
		await init();
		const pack = convert_custom(data.kind, new Uint8Array(data.bytes));
		self.postMessage({pack: pack.buffer}, [pack.buffer]);
	} catch (error) {
		self.postMessage({error: String(error.message || error)});
	}
};
