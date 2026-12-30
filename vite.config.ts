import { createRequire } from 'node:module'
import react from '@vitejs/plugin-react'
import { defineConfig } from 'vite'

const logos = createRequire(import.meta.url)('@iconify-json/logos/icons.json')
const names =
  'git-icon github-icon gitlab-icon nodejs-icon python go gopher neovim vim visual-studio-code visual-studio firefox chrome docker-icon ffmpeg-icon rust npm-icon deno bun typescript-icon pnpm yarn java kotlin-icon ruby php phpstorm slack-icon discord-icon postman-icon redis mysql-icon postgresql mongodb-icon sqlite obsidian-icon figma sublimetext-icon kubernetes terraform-icon android-icon microsoft-edge microsoft-windows-icon terminal intellij-idea jetbrains-icon gradle zoom-icon cloudflare-icon brave blender nginx pycharm webstorm goland grafana spotify-icon dotnet signal swift vivaldi-icon opera ubuntu'.split(
    ' ',
  )
const icons = Object.fromEntries(
  names.map((name) => {
    const item = logos.icons[name]
    if (!item) throw Error(`Missing icon ${name}`)
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${item.width ?? logos.width} ${item.height ?? logos.height}">${item.body}</svg>`
    return [name, `data:image/svg+xml;base64,${Buffer.from(svg).toString('base64')}`]
  }),
)
export default defineConfig(({ mode }) => ({
  plugins: [react()],
  base: './',
  define: { __BRAND_ICONS__: JSON.stringify(icons) },
  clearScreen: false,
  server: { watch: { ignored: ['**/src-tauri/**', '**/target/**', '**/crates/**'] } },
  build: {
    target: 'es2022',
    ...(mode === 'preview'
      ? {
          // The offline preview deliberately inlines the entire app and icon library.
          chunkSizeWarningLimit: 650,
          outDir: 'artifacts/web',
          cssCodeSplit: false,
          rolldownOptions: { output: { codeSplitting: false } },
        }
      : {
          rolldownOptions: {
            output: {
              codeSplitting: { groups: [{ name: 'brands', test: /[\\/]lib[\\/]brands\.ts$/ }] },
            },
          },
        }),
  },
}))
