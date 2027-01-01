/// <reference types="vitest" />

import path from 'node:path';
import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig, type Plugin } from 'vite';

/**
 * React DevTools connects to this port when the renderer runs in development.
 * Keep the script out of production builds so the packaged app never makes a
 * request to localhost.
 */
function reactDevtoolsPlugin(): Plugin {
  return {
    name: 'inject-react-devtools',
    apply: 'serve',
    transformIndexHtml() {
      return [
        {
          tag: 'script',
          attrs: { src: 'http://localhost:8097' },
          injectTo: 'head',
        },
      ];
    },
  };
}

const alias = {
  '@renderer': path.resolve(__dirname, 'src/renderer'),
  '@shared': path.resolve(__dirname, 'src/shared'),
  // The renderer imports the npm `buffer` module directly. Without this alias
  // Vite would resolve the Node builtin named `buffer` for the browser.
  buffer: 'buffer/',
};

// https://vite.dev/config/
export default defineConfig({
  plugins: [react(), reactDevtoolsPlugin(), tailwindcss()],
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
