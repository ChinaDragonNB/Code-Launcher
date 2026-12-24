import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'

export default defineConfig({
  plugins: [react()],
  server: {
    host: '127.0.0.1',
    port: 1428,
    strictPort: true,
    watch: { ignored: ['**/src-tauri/**', '**/.work/**'] },
  },
  build: {
    target: 'safari16',
    license: { fileName: 'licenses/frontend.md' },
  },
})
