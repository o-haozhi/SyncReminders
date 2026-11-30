import { defineConfig } from 'vite';

export default defineConfig({
  clearScreen: false,
  build: {
    rollupOptions: { input: { main: 'index.html', reminder: 'reminder.html' } },
  },
});
