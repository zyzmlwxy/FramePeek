import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import { viteSingleFile } from 'vite-plugin-singlefile'

export default defineConfig(({ mode }) => ({
  base: './',
  plugins: [
    vue(),
    {
      name: 'framepeek-local-launcher',
      // Only the unprocessed source page needs the double-click launcher.
      transformIndexHtml: {
        order: 'pre',
        handler: (html) => html.replace(
          /<!-- local-launcher -->[\s\S]*?<!-- \/local-launcher -->/,
          '<script type="module" src="/src/main.ts"></script>',
        ),
      },
      generateBundle() {
        if (mode === 'portable') {
          this.emitFile({
            type: 'asset',
            fileName: 'open.js',
            source: 'location.replace("./portable/index.html")',
          })
        }
      },
    },
    ...(mode === 'portable' ? [viteSingleFile()] : []),
  ],
  server: { port: 1420, strictPort: true },
  clearScreen: false,
  build: { outDir: mode === 'portable' ? 'portable' : 'dist', target: 'es2022' },
}))
