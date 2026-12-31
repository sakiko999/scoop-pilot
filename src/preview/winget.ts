import type { Client, ManagerRecord, Request } from '../lib/types.ts'

// Bundled examples only. WinGet commands and mirrors never run in preview.
const examples: [string, string, string, string?][] = [
  ['Microsoft.PowerToys', 'Microsoft PowerToys', '0.99.0', '0.98.0'],
  ['Microsoft.VisualStudioCode', 'Visual Studio Code', '1.120.0', '1.118.0'],
  ['Mozilla.Firefox', 'Mozilla Firefox', '155.0', '154.0'],
  ['Microsoft.WindowsTerminal', 'Windows Terminal', '1.24.10621', '1.24.10621'],
  ['Microsoft.PowerShell', 'PowerShell', '7.6.2', '7.6.2'],
  ['7zip.7zip', '7-Zip', '26.01', '26.01'],
  ['Git.Git', 'Git', '2.54.0', '2.54.0'],
  ['GitHub.cli', 'GitHub CLI', '2.92.0', '2.92.0'],
  ['Microsoft.Edge', 'Microsoft Edge', '150.0.1', '150.0.1'],
  ['VideoLAN.VLC', 'VLC media player', '3.0.23', '3.0.23'],
  ['Docker.DockerDesktop', 'Docker Desktop', '4.61.0', '4.61.0'],
  ['Obsidian.Obsidian', 'Obsidian', '1.12.1', '1.12.1'],
  ['OpenJS.NodeJS.LTS', 'Node.js LTS', '24.15.0', '24.15.0'],
  ['Python.Python.3.14', 'Python 3.14', '3.14.5', '3.14.5'],
  ['BurntSushi.ripgrep.MSVC', 'ripgrep', '15.1.0', '15.1.0'],
  ['Figma.Figma', 'Figma', '126.2.0', '126.2.0'],
  ['GitHub.GitHubDesktop', 'GitHub Desktop', '3.5.5'],
  ['Google.Chrome', 'Google Chrome', '150.0.1'],
  ['JetBrains.IntelliJIDEA.Community', 'IntelliJ IDEA Community', '2025.2.2'],
  ['sharkdp.hexyl', 'hexyl', '0.16.0'],
  ['BlenderFoundation.Blender', 'Blender', '5.1.0'],
  ['Discord.Discord', 'Discord', '1.0.9'],
  ['Microsoft.DotNet.SDK.10', 'Microsoft .NET SDK 10', '10.0.100'],
  ['Microsoft.VisualStudio.2022.Community', 'Visual Studio Community 2022', '17.14.1'],
  ['AhmedNefzaoui.MisterDownloadManager', 'Mister Download Manager', '0.6.1'],
  ['Notepad++.Notepad++', 'Notepad++', '8.9.1'],
]
const wait = () => new Promise((resolve) => setTimeout(resolve, 160))
export function winGetDemo(activeSource: () => string = () => 'winget') {
  const all = examples.map(([id, name, version]) => ({
    id,
    name,
    version,
    available: null,
    multiple: false,
    pin: null,
  }))
  const installed = new Map(examples.map(([id, , , current]) => [id, current]))
  const pins = new Map<string, string>()
  const api: Pick<Client, 'inventory' | 'search' | 'details'> = {
    inventory: async () => {
      await wait()
      const packages: ManagerRecord[] = []
      for (const item of all) {
        const version = installed.get(item.id)
        if (version)
          packages.push({
            ...item,
            version,
            pin: pins.get(item.id) ?? null,
            available: !pins.has(item.id) && version !== item.version ? item.version : null,
          })
      }
      return {
        version: 'v1.12.350',
        supportsPins: true,
        checkedAt: Date.now(),
        packages,
        ignored: 0,
        warning: null,
      }
    },
    search: async (_, query) => {
      await wait()
      return {
        packages: all.filter((p) =>
          [p.id, p.name].join(' ').toLowerCase().includes(query.toLowerCase()),
        ),
        ignored: 0,
        limited: false,
      }
    },
    details: async (_, id) => {
      await wait()
      const item = all.find((p) => p.id === id)
      if (!item) throw Error('Unknown WinGet ID')
      return `${item.name} [${id}]\nVersion: ${item.version}\nPublisher: ${id.split('.')[0]}\nSource: ${activeSource()}\n\nwinget show --id ${id} --exact --source ${activeSource()}`
    },
  }
  return {
    api,
    apply(req: Request) {
      if (!('id' in req)) return
      const item = all.find((p) => p.id === req.id)
      if (!item) throw Error('Unknown WinGet ID')
      if (req.kind === 'hold') pins.set(item.id, 'Blocking')
      else if (req.kind === 'unhold') pins.delete(item.id)
      else if (req.kind === 'uninstall') installed.delete(item.id)
      else installed.set(item.id, item.version)
    },
  }
}
