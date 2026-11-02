import * as bindgen from './app.js';

let wasmInited = false;
function ensureInit(module, memory) {
    if (!wasmInited) {
        bindgen.initSync({ module, memory });
        wasmInited = true;
    }
}

// Должно совпадать с MAX_FRAMES в crates/libs/vibraudio-web/src/backend.rs
const MAX_FRAMES = 256;

class CaptureProcessor extends AudioWorkletProcessor {
    constructor(options) {
        super();
        const { module, memory } = options.processorOptions;
        ensureInit(module, memory);
        this.mem = memory;
        this.inPtr = bindgen.input_ptr();
        // View создаётся ОДИН РАЗ. Данные не копируются — это окно в wasm-память.
        this._buf = new Float32Array(this.mem.buffer, this.inPtr, MAX_FRAMES * 2);
        this._logged = false;
    }

    process(inputs) {
        const input = inputs[0];
        if (!input || !input[0]) return true;

        const inL = input[0];
        const inR = input[1] || inL;
        let frames = inL.length;

        if (!this._logged) {
            console.log('CaptureProcessor quantum =', frames);
            this._logged = true;
        }

        if (frames > MAX_FRAMES) {
            console.error('CaptureProcessor: quantum', frames, '> MAX_FRAMES', MAX_FRAMES);
            frames = MAX_FRAMES;
        }

        // Если memory.grow случился — view detached, пересоздаём.
        if (this._buf.buffer.byteLength === 0) {
            console.error('CaptureProcessor: detached buffer, recreating view');
            this._buf = new Float32Array(this.mem.buffer, this.inPtr, MAX_FRAMES * 2);
        }

        const buf = this._buf;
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
        this._buf = new Float32Array(this.mem.buffer, this.outPtr, MAX_FRAMES * 2);
        this._logged = false;
    }

    process(_inputs, outputs) {
        const output = outputs[0];
        if (!output || !output[0]) return true;

        const outL = output[0];
        const outR = output[1] || outL;
        let frames = outL.length;

        if (!this._logged) {
            console.log('PlaybackProcessor quantum =', frames);
            this._logged = true;
        }

        if (frames > MAX_FRAMES) {
            console.error('PlaybackProcessor: quantum', frames, '> MAX_FRAMES', MAX_FRAMES);
            frames = MAX_FRAMES;
        }

        if (this._buf.buffer.byteLength === 0) {
            console.error('PlaybackProcessor: detached buffer, recreating view');
            this._buf = new Float32Array(this.mem.buffer, this.outPtr, MAX_FRAMES * 2);
        }

        bindgen.playback_process(frames);

        const buf = this._buf;
        for (let i = 0; i < frames; i++) {
            outL[i] = buf[i * 2];
            outR[i] = buf[i * 2 + 1];
        }

        // Если выход моно (outR === outL) — восстанавливаем левый канал,
        // иначе второй проход затёр его правым.
        if (output.length === 1) {
            for (let i = 0; i < frames; i++) {
                outL[i] = buf[i * 2];
            }
        }

        return true;
    }
}

registerProcessor('vibraudio-capture', CaptureProcessor);
registerProcessor('vibraudio-playback', PlaybackProcessor);
