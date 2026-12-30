// A prefix for release assets, never an HTTP proxy passed to WinGet or Git.
export const publicPrefix = 'https://gh-proxy.org/'
export function proxyPrefix(value: string): string | null {
  const text = value.trim()
  if (
    !/^https?:\/\/[^/]/.test(text) ||
    text.length > 512 ||
    /[\s\\@?#%]/.test(text) ||
    text.split('/').some((segment) => segment === '.' || segment === '..') ||
    text.slice(text.indexOf('://') + 3).includes('://') ||
    Array.from(text).some((ch) => ch.charCodeAt(0) < 32 || ch.charCodeAt(0) === 127)
  )
    return null
  try {
    const url = new URL(text)
    const local =
      ['[::1]', 'localhost'].includes(url.hostname) || /^127\.\d+\.\d+\.\d+$/.test(url.hostname)
    if (
      (url.protocol !== 'https:' && !local) ||
      !/^[/a-z0-9._~-]+$/i.test(url.pathname) ||
      !url.hostname ||
      url.username ||
      url.password ||
      url.search ||
      url.hash
    )
      return null
    return `${url.href.replace(/\/+$/, '')}/`
  } catch {
    return null
  }
}
