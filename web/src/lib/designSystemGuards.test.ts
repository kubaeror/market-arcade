/// <reference types="node" />
import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'

const modules = import.meta.glob<string>('../**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
})
const css = readFileSync('src/index.css', 'utf8')
const production = Object.entries(modules).filter(
  ([path]) =>
    /\.(ts|tsx)$/.test(path) &&
    !/\.(test|spec)\.(ts|tsx)$/.test(path) &&
    !path.endsWith('/test/setup.ts'),
)

/** Decorative OfficeScene art intentionally keeps its custom sky/room palette inline. */
const RAW_HEX_UTILITY_ALLOWLIST = new Set([
  // Decorative office scene art keeps its custom sky/room palette inline.
  'components/office/OfficeScene.tsx',
])

/** SkinCard's rounded-[9px] is intentionally retained and asserted by its visual contract test; token equals 9px. */
const ARBITRARY_RADIUS_ALLOWLIST = new Set(['components/skins/SkinCard.tsx'])

/** Profile picker/landing screens intentionally retain their intrinsic widths. */
const PAGE_WIDTH_ALLOWLIST = new Set([
  'pages/profiles/ProfilePickerPage.tsx',
  'pages/profiles/landing/LandingHeader.tsx',
  'pages/profiles/landing/LandingSearch.tsx',
])

/**
 * Decorative office scene art keeps literal hex colors inline for the rendered
 * room scene; every other inline-style hex has been migrated to theme vars,
 * ItemFrame or shared hero tokens.
 */
const INLINE_HEX_ALLOWLIST = new Set(['components/office/OfficeScene.tsx'])

function relative(file: string): string {
  return file.replace(/^\.\.\//, '')
}

describe('design-system guards', () => {
  it('has no functional text below 10px', () => {
    const offenders: string[] = []
    for (const [file, text] of production) {
      text.split('\n').forEach((line, index) => {
        for (const match of line.matchAll(/text-\[([0-9.]+)px\]/g)) {
          if (Number(match[1]) < 10) {
            offenders.push(`${relative(file)}:${index + 1}: ${line.trim()}`)
          }
        }
      })
    }
    expect(offenders).toEqual([])
  })

  it('does not add raw hex color utilities outside the migration allowlist', () => {
    const pattern =
      /\b(?:bg|text|border|from|via|to|fill|stroke|ring|shadow|decoration|accent|outline)-\[[^\]]*#[0-9a-fA-F]{3,8}/
    const offenders: string[] = []
    for (const [file, text] of production) {
      const rel = relative(file)
      if (RAW_HEX_UTILITY_ALLOWLIST.has(rel)) {
        continue
      }
      text.split('\n').forEach((line, index) => {
        if (pattern.test(line)) {
          offenders.push(`${rel}:${index + 1}: ${line.trim()}`)
        }
      })
    }
    expect(offenders).toEqual([])
  })

  it('uses radius tokens instead of arbitrary radii outside the SkinCard contract', () => {
    const offenders: string[] = []
    for (const [file, text] of production) {
      const rel = relative(file)
      if (ARBITRARY_RADIUS_ALLOWLIST.has(rel)) {
        continue
      }
      text.split('\n').forEach((line, index) => {
        if (/rounded-\[[^\]]+\]/.test(line)) {
          offenders.push(`${rel}:${index + 1}: ${line.trim()}`)
        }
      })
    }
    expect(offenders).toEqual([])
  })

  it('does not add literal inline-style hex colors outside the migration allowlist', () => {
    const offenders: string[] = []
    for (const [file, text] of production) {
      const rel = relative(file)
      if (INLINE_HEX_ALLOWLIST.has(rel)) {
        continue
      }
      for (const match of text.matchAll(/style=\{\{.*?\}\}/gs)) {
        if (!/#[0-9a-fA-F]{3,8}\b/.test(match[0])) {
          continue
        }
        const line = text.slice(0, match.index).split('\n').length
        offenders.push(`${rel}:${line}: ${match[0].split('\n')[0]?.trim()}`)
      }
    }
    expect(offenders).toEqual([])
  })

  it('keeps page roots on the shared PageShell widths outside legacy allowlist', () => {
    const offenders: string[] = []
    for (const [file, text] of production) {
      const rel = relative(file)
      if (!rel.startsWith('pages/') || PAGE_WIDTH_ALLOWLIST.has(rel)) {
        continue
      }
      text.split('\n').forEach((line, index) => {
        if (/mx-auto.*max-w-/.test(line)) {
          offenders.push(`${rel}:${index + 1}: ${line.trim()}`)
        }
      })
    }
    expect(offenders).toEqual([])
  })

  it('exposes shared shell, type, radius and semantic surface tokens', () => {
    for (const token of [
      '--shell-header-height',
      '--shell-sticky-top',
      '--text-micro',
      '--text-label',
      '--text-body',
      '--text-body-lg',
      '--text-price',
      '--radius-card',
      '--radius-panel',
      '--radius-control',
      '--hero-surface',
      '--color-menu',
      '--color-overlay',
    ]) {
      expect(css, token).toContain(token)
    }
  })

  it('uses canonical Badge tones in production JSX, including dynamic tone expressions (legacy aliases remain public API only)', () => {
    const legacyAlias = /['"](?:lavender-dim|mint|brand)['"]/
    const offenders: string[] = []
    for (const [file, text] of production) {
      const rel = relative(file)
      if (rel === 'components/ui/Badge.tsx') {
        continue
      }
      for (const match of text.matchAll(/<Badge\b/g)) {
        const start = match.index ?? 0
        let index = start + match[0].length
        let braces = 0
        let quote: string | null = null
        let tagEnd = -1
        while (index < text.length) {
          const char = text[index]
          if (quote) {
            if (char === '\\') {
              index += 2
              continue
            }
            if (char === quote) {
              quote = null
            }
          } else if (char === "'" || char === '"' || char === '`') {
            quote = char
          } else if (char === '{') {
            braces += 1
          } else if (char === '}') {
            braces -= 1
          } else if (char === '>' && braces === 0) {
            tagEnd = index
            break
          }
          index += 1
        }
        if (tagEnd < 0) {
          continue
        }
        const tag = text.slice(start, tagEnd + 1)
        if (/\btone\s*=/.test(tag) && legacyAlias.test(tag)) {
          const line = text.slice(0, start).split('\n').length
          offenders.push(`${rel}:${line}: ${tag.split('\n')[0]?.trim()}`)
        }
      }
      // Helper maps/functions typed as BadgeTone must use canonical values too.
      if (text.includes('BadgeTone')) {
        text.split('\n').forEach((line, index) => {
          const trimmed = line.trim()
          if (
            trimmed.startsWith('*') ||
            trimmed.startsWith('|') ||
            /\b(?:export\s+)?type\s/.test(line)
          ) {
            return
          }
          if (legacyAlias.test(line)) {
            offenders.push(`${rel}:${index + 1}: ${trimmed}`)
          }
        })
      }
    }
    expect(offenders).toEqual([])
  })

  it('gives icon-only buttons an accessible label', () => {
    const iconOnly = /^(?:<[A-Za-z][^>]*?\/>\s*)+$/
    const offenders: string[] = []
    for (const [file, text] of production) {
      if (!/\.tsx$/.test(file)) {
        continue
      }
      for (const match of text.matchAll(/<button\b/g)) {
        const start = match.index ?? 0
        let index = start + match[0].length
        let braces = 0
        let quote: string | null = null
        let tagEnd = -1
        while (index < text.length) {
          const char = text[index]
          if (quote) {
            if (char === '\\') {
              index += 2
              continue
            }
            if (char === quote) {
              quote = null
            }
          } else if (char === "'" || char === '"' || char === '`') {
            quote = char
          } else if (char === '{') {
            braces += 1
          } else if (char === '}') {
            braces -= 1
          } else if (char === '>' && braces === 0) {
            tagEnd = index
            break
          }
          index += 1
        }
        if (tagEnd < 0) {
          continue
        }
        const tag = text.slice(start, tagEnd + 1)
        const close = text.indexOf('</button>', tagEnd)
        if (close < 0) {
          continue
        }
        const inner = text.slice(tagEnd + 1, close).trim()
        if (
          /aria-label|aria-labelledby/.test(tag) ||
          inner.includes('sr-only') ||
          !(iconOnly.test(inner) || inner === '{icon}' || inner === '{Icon}')
        ) {
          continue
        }
        const line = text.slice(0, start).split('\n').length
        offenders.push(`${relative(file)}:${line}: ${inner.slice(0, 60)}`)
      }
    }
    expect(offenders).toEqual([])
  })

  it('keeps Tabs as the single tab implementation with no dead segment marker', () => {
    const tabs = production.find(([file]) => file.endsWith('/ui/Tabs.tsx'))?.[1] ?? ''
    expect(tabs).toContain('role="tablist"')
    expect(tabs).not.toContain('data-segment-marker')
    const offenders: string[] = []
    for (const [file, text] of production) {
      if (file.endsWith('/ui/Tabs.tsx')) {
        continue
      }
      if (/role=["']tab(?:list)?["']/.test(text)) {
        offenders.push(relative(file))
      }
      if (text.includes('data-segment-marker')) {
        offenders.push(`${relative(file)} (segment marker)`)
      }
    }
    expect(offenders).toEqual([])
    const portfolio = production.find(([file]) => file.endsWith('/portfolio/PortfolioPage.tsx'))?.[1] ?? ''
    expect(portfolio).toContain('SegmentedControl')
    const tradeHeader = production.find(([file]) => file.endsWith('/trade/TradePageHeader.tsx'))?.[1] ?? ''
    expect(tradeHeader).toContain('PageNav')
    const wanted = production.find(([file]) => file.endsWith('/exchange/WantedTargetSection.tsx'))?.[1] ?? ''
    expect(wanted).toContain('SegmentedControl')
  })
})
