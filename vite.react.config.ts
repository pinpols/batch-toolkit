import { fileURLToPath, URL } from 'node:url'
import tailwindcss from '@tailwindcss/vite'
import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

export default defineConfig({
  plugins: [react(), tailwindcss()],
  optimizeDeps: {
    entries: ['react.html'],
  },
  resolve: {
    alias: {
      '@': fileURLToPath(new URL('./src', import.meta.url)),
    },
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    open: '/react.html',
  },
  build: {
    outDir: 'dist-react',
    emptyOutDir: true,
    rollupOptions: {
      input: fileURLToPath(new URL('./react.html', import.meta.url)),
    },
  },
})
