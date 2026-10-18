// --- Playback: принимает данные из Rust, отдаёт в output ---
class VibraudioPlaybackProcessor extends AudioWorkletProcessor {
  constructor() {
    super();
    this.buffer = new Float32Array(0);
    this.port.onmessage = (event) => {
      const data = event.data;
      if (data instanceof Float32Array) {
        const newBuf = new Float32Array(this.buffer.length + data.length);
        newBuf.set(this.buffer, 0);
        newBuf.set(data, this.buffer.length);
        this.buffer = newBuf;
      }
    };
  }

  process(inputs, outputs) {
    const output = outputs[0];
    const frames = output[0].length;
    const channels = output.length;
    const needed = frames * channels;

    if (this.buffer.length >= needed) {
      for (let i = 0; i < frames; i++) {
        for (let ch = 0; ch < channels; ch++) {
          output[ch][i] = this.buffer[i * channels + ch];
        }
      }
      this.buffer = this.buffer.slice(needed);
    } else {
      for (let ch = 0; ch < channels; ch++) {
        output[ch].fill(0);
      }
    }
    return true;
  }
}
registerProcessor("vibraudio-playback", VibraudioPlaybackProcessor);

// --- Capture: читает input (микрофон), отправляет в Rust ---
class VibraudioCaptureProcessor extends AudioWorkletProcessor {
  process(inputs, outputs) {
    const input = inputs[0];
    if (input && input[0]) {
      this.port.postMessage(input[0]);
    }
    return true;
  }
}
registerProcessor("vibraudio-capture", VibraudioCaptureProcessor);
