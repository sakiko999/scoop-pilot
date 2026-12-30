import type { LucideIcon } from 'lucide-react'
import {
  BookOpenText,
  Box,
  CloudDownload,
  CodeXml,
  FileArchive,
  FileJson,
  FileTerminal,
  Globe,
  Monitor,
  Search,
  Terminal,
  Triangle,
} from 'lucide-react'
import type { CSSProperties } from 'react'

import { brandIcons } from '../lib/brands.ts'

const aliases: Record<string, string> = {
  git: 'git-icon',
  'git-lfs': 'git-icon',
  gh: 'github-icon',
  github: 'github-icon',
  nodejs: 'nodejs-icon',
  'nodejs-lts': 'nodejs-icon',
  vscode: 'visual-studio-code',
  googlechrome: 'chrome',
  docker: 'docker-icon',
  ffmpeg: 'ffmpeg-icon',
  typescript: 'typescript-icon',
  npm: 'npm-icon',
  kotlin: 'kotlin-icon',
  slack: 'slack-icon',
  discord: 'discord-icon',
  postman: 'postman-icon',
  mysql: 'mysql-icon',
  mongodb: 'mongodb-icon',
  obsidian: 'obsidian-icon',
  'sublime-text': 'sublimetext-icon',
  kubectl: 'kubernetes',
  terraform: 'terraform-icon',
  'android-studio': 'android-icon',
  rustup: 'rust',
  'windows-terminal': 'terminal',
  zoom: 'zoom-icon',
  cloudflared: 'cloudflare-icon',
  spotify: 'spotify-icon',
  vivaldi: 'vivaldi-icon',
}
const special: Record<string, [LucideIcon, string]> = {
  '7zip': [FileArchive, '#525d6d'],
  aria2: [CloudDownload, '#009d8c'],
  fzf: [Search, '#8845bb'],
  fastfetch: [Monitor, '#208cda'],
  jq: [FileJson, '#b16c0a'],
  sudo: [Terminal, '#363b43'],
  pwsh: [Terminal, '#117fd2'],
  powershell: [Terminal, '#117fd2'],
  ripgrep: [Search, '#bd521e'],
  wget: [CloudDownload, '#0091cf'],
  curl: [Globe, '#197498'],
  zig: [Triangle, '#cd8111'],
  bat: [FileTerminal, '#506dce'],
  cmake: [Triangle, '#0598c3'],
  vlc: [Triangle, '#ed8404'],
  vim: [CodeXml, '#18814b'],
  man: [BookOpenText, '#2e9567'],
}
const fills = ['#2a84b2', '#16786a', '#8568cc', '#916129', '#5471cc', '#bb4982', '#587485', '#aa5422']
export function PackageIcon({ name, size = 18 }: { name: string; size?: number }) {
  const base = name
    .toLowerCase()
    .replace(/-(?:nightly|portable|beta|bin|insiders)$/, '')
    .replace(/^(python|nodejs)\d+$/, '$1')
    .replace(/^(temurin|openjdk|oraclejdk).*/, 'java')
  const brand = Object.hasOwn(aliases, base) ? aliases[base] : base
  const image = brandIcons.get(brand)
  const [Glyph, fill] = Object.hasOwn(special, base)
    ? special[base]
    : [Box, fills[Array.from(base).reduce((h, c) => (h * 31 + c.charCodeAt(0)) >>> 0, 0) % fills.length]]
  const style = { width: size, height: size, '--icon-fill': fill } as CSSProperties
  if (image)
    return (
      <img
        src={image}
        className={`pkg-icon brand brand-${brand}`}
        style={style}
        draggable={false}
        alt=""
      />
    )
  return (
    <span className="pkg-icon generated-icon" style={style} aria-hidden>
      <Glyph size={size * 0.76} strokeWidth={1.9} />
    </span>
  )
}
