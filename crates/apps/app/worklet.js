import * as bindgen from './app.js';

class VibraudioPlaybackProcessor extends AudioWorkletProcessor {
    constructor(options) {
        super();
        const { module, memory, processorHandle } = options.processorOptions;
        bindgen.initSync({ module, memory });
        this.handle = processorHandle;
        bindgen.init_processor(this.handle, sampleRate, 128);
    }

    process(inputs, outputs) {
        const out = outputs[0];
        const frames = out[0].length;
        const ch = out.length;

        bindgen.process_playback(this.handle, frames);

        const outPtr = bindgen.playback_output_ptr(this.handle);
        const outBuf = new Float32Array(memory.buffer, outPtr, frames * ch);
        for (let i = 0; i < frames; i++) {
            for (let c = 0; c < ch; c++) {
                out[c][i] = outBuf[i * ch + c];
            }
        }
        return true;
    }
}
registerProcessor("vibraudio-playback", VibraudioPlaybackProcessor);

class VibraudioCaptureProcessor extends AudioWorkletProcessor {
    constructor(options) {
        super();
        const { module, memory, processorHandle } = options.processorOptions;
        bindgen.initSync({ module, memory });
        this.handle = processorHandle;
        bindgen.init_processor(this.handle, sampleRate, 128);
    }

    process(inputs, outputs) {
        const input = inputs[0];
        if (!input || !input[0]) return true;

        const frames = input[0].length;
        const ch = input.length;

        const inPtr = bindgen.capture_input_ptr(this.handle);
        const inBuf = new Float32Array(memory.buffer, inPtr, frames * ch);
        for (let i = 0; i < frames; i++) {
            for (let c = 0; c < ch; c++) {
                inBuf[i * ch + c] = input[c][i];
            }
        }

        bindgen.process_capture(this.handle, frames);
        return true;
    }
}
registerProcessor("vibraudio-capture", VibraudioCaptureProcessor);
