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
        const inCh = input[0];
        const frames = inCh.length;
        const buf = new Float32Array(this.mem.buffer, this.inPtr, frames);
        buf.set(inCh);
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
        const outCh = output[0];
        const frames = outCh.length;
        bindgen.playback_process(frames);
        const buf = new Float32Array(this.mem.buffer, this.outPtr, frames);
        outCh.set(buf);
        if (output[1]) output[1].set(buf);
        return true;
    }
}

registerProcessor('vibraudio-capture',  CaptureProcessor);
registerProcessor('vibraudio-playback', PlaybackProcessor);
