import * as bindgen from './app.js';

let wasmInited = false;
function ensureInit(module, memory) {
    if (!wasmInited) {
        bindgen.initSync({ module, memory });
        wasmInited = true;
    }
}

class CaptureProcessor extends AudioWorkletProcessor {
    constructor(options) {
        super();
        const { module, memory } = options.processorOptions;
        ensureInit(module, memory);
        this.mem = memory;
        this.inPtr = bindgen.input_ptr();
    }
    process(inputs) {
        const input = inputs[0];
        if (!input || !input[0]) return true;
        const inL = input[0];
        const inR = input[1] || inL;
        const frames = inL.length;
        const buf = new Float32Array(this.mem.buffer, this.inPtr, frames * 2);
        for (let i = 0; i < frames; i++) {
            buf[i * 2] = inL[i];
            buf[i * 2 + 1] = inR[i];
        }
        bindgen.capture_process(frames);
        return true;
    }
}

class PlaybackProcessor extends AudioWorkletProcessor {
    constructor(options) {
        super();
        const { module, memory } = options.processorOptions;
        ensureInit(module, memory);
        this.mem = memory;
        this.outPtr = bindgen.output_ptr();
    }
    process(_inputs, outputs) {
        const output = outputs[0];
        if (!output || !output[0]) return true;
        const outL = output[0];
        const outR = output[1] || outL;
        const frames = outL.length;
        bindgen.playback_process(frames);
        const buf = new Float32Array(this.mem.buffer, this.outPtr, frames * 2);
        for (let i = 0; i < frames; i++) {
            outL[i] = buf[i * 2];
            outR[i] = buf[i * 2 + 1];
        }
        return true;
    }
}

registerProcessor('vibraudio-capture', CaptureProcessor);
registerProcessor('vibraudio-playback', PlaybackProcessor);
