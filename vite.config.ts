import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import { viteSingleFile } from 'vite-plugin-singlefile'

export default defineConfig(({ mode }) => ({
  base: './',
  plugins: [vue(), ...(mode === 'portable' ? [viteSingleFile()] : [])],
  server: { port: 1420, strictPort: true },
  clearScreen: false,
  build: { outDir: mode === 'portable' ? 'portable' : 'dist', target: 'es2022' },
}))
