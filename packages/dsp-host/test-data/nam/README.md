# NAM golden data

- `wavenet_a1_standard.nam`: `example_models/wavenet_a1_standard.nam` from
  https://github.com/sdatkinson/NeuralAmpModelerCore (MIT, Copyright (c) 2023 Steven Atkinson).
- `input.f32`: 9600 little-endian f32 samples at 48 kHz: three decaying sines (110, 220, 329.6 Hz)
  plus a little LCG noise.
- `reference.f32`: that input run through the reference C++ runtime (`nam::get_dsp`, `Reset(48000, 128)`,
  128-frame blocks, double buffers, output narrowed to f32).

Regenerate: build NeuralAmpModelerCore with g++ (`-std=c++20`, include its `Dependencies/*`), run a
10-line `main` that loads the model, feeds `input.f32`, and writes `reference.f32`. See ADR-0009.
