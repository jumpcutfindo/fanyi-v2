import path from 'node:path';
import { defineConfig } from 'vitest/config';

const alias = {
  '@renderer': path.resolve(__dirname, 'src/renderer'),
  '@shared': path.resolve(__dirname, 'src/shared'),
  buffer: 'buffer/',
};

export default defineConfig({
  resolve: {
    alias,
  },
  test: {
    globals: true,
    environment: 'jsdom',
    setupFiles: './src/test/setup.ts',
    alias,
  },
});
