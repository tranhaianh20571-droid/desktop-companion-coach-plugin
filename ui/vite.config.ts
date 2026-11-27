import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import { fileURLToPath, URL } from 'node:url'

// Plugin pages load from http://plugin.localhost/<id>/<window>/ui/..., so every
// asset reference must stay relative.
export default defineConfig({
  base: './',
  plugins: [react()],
  resolve: {
    alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) },
  },
  build: {
    outDir: 'dist',
    rollupOptions: {
      input: {
        main: fileURLToPath(new URL('./index.html', import.meta.url)),
        model: fileURLToPath(new URL('./model/index.html', import.meta.url)),
      },
    },
  },
})
