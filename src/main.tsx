import { createRoot } from 'react-dom/client'
import { App, Loading } from './App.tsx'
import { createClient } from './lib/client.ts'
import './styles/app.css'

const mount = document.getElementById('root')
if (!mount) throw Error('Missing application root')
const root = createRoot(mount)
async function start() {
  root.render(<Loading />)
  try {
    const client = await createClient()
    const [settings, catalog, tasks] = await Promise.all([
      client.settings(),
      client.catalog(),
      client.tasks(),
    ])
    root.render(<App initial={{ client, settings, catalog, tasks }} />)
  } catch (e) {
    root.render(<Loading error={String(e)} retry={() => void start()} />)
  }
}
void start()
