import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

export default defineConfig({
  plugins: [react()],
  build: { target: 'es2022' },
  worker: { format: 'es' },
  server: {
    // The dev server must reproduce what the board sends in production, or
    // performance.now() is coarsened and the timings the app displays are
    // rounded to the nearest millisecond.
    headers: {
      'Cross-Origin-Opener-Policy': 'same-origin',
      'Cross-Origin-Embedder-Policy': 'require-corp',
    },
  },
});
