import { describe, expect, it } from 'vitest'

const modules = import.meta.glob<string>('../**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
})

function isProduction(path: string): boolean {
  return (
    /\.(ts|tsx)$/.test(path) &&
    !/\.(test|spec)\.(ts|tsx)$/.test(path) &&
    !/\.testSupport\.(ts|tsx)$/.test(path) &&
    !path.includes('/test/')
  )
}

const productionEntries = Object.entries(modules).filter(([path]) => isProduction(path))

function source(relative: string): string {
  const local = relative.startsWith('lib/') ? `./${relative.slice('lib/'.length)}` : null
  const entry =
    modules[`../${relative}`] ??
    (local ? modules[local] : undefined) ??
    Object.entries(modules).find(([key]) => key.endsWith(`/${relative}`))?.[1]
  if (entry == null) {
    throw new Error(`missing source module ${relative}`)
  }
  return entry
}

describe('copy/formatting guards', () => {
  it('has no literal (s) pluralization in production copy', () => {
    const offenders: string[] = []
    for (const [file, text] of productionEntries) {
      text.split('\n').forEach((line: string, index: number) => {
        if (/\b[a-zA-Z]+\(s\)/.test(line)) {
          offenders.push(`${file}:${index + 1}: ${line.trim()}`)
        }
      })
    }
    expect(offenders).toEqual([])
  })

  it('does not replace snake_case enums inline in components or pages', () => {
    const offenders: string[] = []
    for (const [file, text] of productionEntries) {
      if (!file.includes('/components/') && !file.includes('/pages/')) {
        continue
      }
      text.split('\n').forEach((line: string, index: number) => {
        if (/\.replace\(\/_\/g,\s*['"] ['"]\)/.test(line)) {
          offenders.push(`${file}:${index + 1}: ${line.trim()}`)
        }
      })
    }
    expect(offenders).toEqual([])
  })

  it('does not fall back to raw profile labels or raw promo IDs in copy', () => {
    for (const [file, text] of productionEntries) {
      expect(text, file).not.toMatch(/`Profile \$\{/)
      expect(text, file).not.toMatch(/`Promo \$\{/)
      expect(text, file).not.toMatch(/Trade locked: \$\{/)
    }
  })

  it('uses shared world-time/error formatting helpers for key surfaces', () => {
    const credit = source('components/credit/CreditHistoryPanel.tsx')
    expect(credit).toContain('formatWorldTime(entry.at_ms)')
    expect(credit).not.toContain('formatDateTime')
    const states = source('components/ui/States.tsx')
    expect(states).toContain('Error details')
    const sell = source('components/vault/SellToVaultModal.tsx')
    expect(sell).toContain('sellToVaultCtaLabel(')
    expect(source('lib/sell.ts')).toContain("pluralize(selectedCount, 'item')")
  })

  it('renders enum labels through the shared map rather than raw values', () => {
    expect(source('components/lots/LotBidHistory.tsx')).toContain('lotBidStatusLabel')
    expect(source('components/exchange/WantedAdCard.tsx')).toContain('wantedStatusLabel')
    expect(source('components/exchange/WantedAdCard.tsx')).not.toContain('humanizeKey(ad.status)')
    expect(source('components/trade/TradeInspectModal.tsx')).toContain('certificateTierLabel')
    expect(source('pages/office/OfficePublicPage.tsx')).toContain('difficultyLabel')
    expect(source('components/market/OrderBookPanel.tsx')).toContain('orderStatusLabel')
  })

  it('does not render raw API error-code prefixes in production copy', () => {
    const offenders: string[] = []
    for (const [file, text] of productionEntries) {
      text.split('\n').forEach((line: string, index: number) => {
        if (/\$\{[^}]*\.code\}: /.test(line)) {
          offenders.push(`${file}:${index + 1}: ${line.trim()}`)
        }
      })
    }
    expect(offenders).toEqual([])
  })

  it('keeps residual contact/lot IDs as compact secondary references', () => {
    expect(source('components/network/ContactInboxTab.tsx')).toContain('shortRef(offer.id)')
    expect(source('components/network/ContactInboxTab.tsx')).not.toMatch(/>\s*\{offer\.id\}/)
    expect(source('components/lots/LotDetailModal.tsx')).toContain('shortRef(updated.id)')
    expect(source('components/lots/LotDetailModal.tsx')).toContain('shortRef(lot.id)')
  })
})
