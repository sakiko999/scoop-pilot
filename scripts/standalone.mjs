import { readdir, readFile, writeFile } from 'node:fs/promises'
import { join } from 'node:path'

const dir = 'artifacts/web'
const files = await readdir(join(dir, 'assets'))
const asset = async (ext) => {
  const names = files.filter((file) => file.endsWith(`.${ext}`))
  if (names.length !== 1) throw Error(`Expected one ${ext} file, found ${names.join(', ')}`)
  return readFile(join(dir, 'assets', names[0]), 'utf8')
}
const [template, js, css, svg] = await Promise.all([
  readFile(join(dir, 'index.html'), 'utf8'),
  asset('js'),
  asset('css'),
  asset('svg'),
])
const html = template
  .replace(
    /<link rel="icon"[^>]*>/,
    () => `<link rel="icon" href="data:image/svg+xml;base64,${Buffer.from(svg).toString('base64')}"/>`,
  )
  .replace(/<link rel="stylesheet"[^>]*>/, () => `<style>${css}</style>`)
  .replace(
    /<script type="module"[^>]*><\/script>/,
    () => `<script type="module">${js.replaceAll('</script', '<\\/script')}</script>`,
  )
if (html.includes('src="./assets/') || html.includes('href="./assets/'))
  throw Error('External references in preview')
await writeFile('artifacts/Scoop-Pilot-preview.html', html)
