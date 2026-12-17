import path from 'node:path';
import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

/**
 * Renderer-only Vite config for the Tauri host. It deliberately drops
 * `vite-plugin-electron`, the Electron preload build, and the Node polyfills;
 * Tauri serves these assets from its own dev server and bundles `dist` in
 * production. Keep the Electron config in `vite.config.ts` untouched.
 */
const alias = {
  '@main': path.resolve(__dirname, 'src/main'),
  '@renderer': path.resolve(__dirname, 'src/renderer'),
  '@shared': path.resolve(__dirname, 'src/shared'),
  // The renderer still imports the npm `buffer` module directly. Without this
  // alias Vite externalizes the Node builtin named `buffer` for the browser.
  // S2-5 replaces renderer `Buffer` usage with `ArrayBuffer`, which removes
  // the need for this polyfill.
  buffer: 'buffer/',
};

// https://vite.dev/config/
export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: {
    alias,
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ['**/src-tauri/**'],
    },
  },
  build: {
    outDir: 'dist',
  },
});
