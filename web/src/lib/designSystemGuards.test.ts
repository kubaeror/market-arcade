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

/** Legacy screens queued for migration in H2–H6; each entry should shrink. */
const RAW_HEX_UTILITY_ALLOWLIST = new Set([
  'components/inventory/InventoryBulkBar.tsx',
  'components/inventory/InventoryControls.tsx',
  'components/layout/CatchupOverlay.tsx',
  'components/layout/ProfileMenu.tsx',
  'components/layout/WorldClockSpeed.tsx',
  'components/news/GazetteTab.tsx',
  'components/news/TapeTab.tsx',
  'components/news/gazette/GazetteCover.tsx',
  'components/office/OfficeCabinet.tsx',
  'components/office/OfficeScene.tsx',
  'components/quests/QuestTracker.tsx',
  'components/tradeup/TradeUpPreviewSummary.tsx',
  'pages/inventory/ContainerBayPage.tsx',
  'pages/profiles/ProfileCard.tsx',
  'pages/profiles/landing/LandingSearch.tsx',
])

/** SkinCard's rounded-[9px] is asserted by its visual contract test; token equals 9px. */
const ARBITRARY_RADIUS_ALLOWLIST = new Set(['components/skins/SkinCard.tsx'])

/** Page roots still on legacy widths; PageShell migration completes in H2–H5. */
const PAGE_WIDTH_ALLOWLIST = new Set([
  'pages/armory/ArmoryPage.tsx',
  'pages/booms/StickerBoomPage.tsx',
  'pages/collections/CollectionsPage.tsx',
  'pages/credit/CreditPage.tsx',
  'pages/hallOfFame/HallOfFamePage.tsx',
  'pages/inventory/ContainerBayPage.tsx',
  'pages/inventory/InventoryPage.tsx',
  'pages/journal/JournalPage.tsx',
  'pages/network/NetworkPage.tsx',
  'pages/news/NewsroomPage.tsx',
  'pages/office/OfficePage.tsx',
  'pages/office/OfficePublicPage.tsx',
  'pages/operator/OperatorPage.tsx',
  'pages/predictions/PredictionDetailPage.tsx',
  'pages/predictions/PredictionsPage.tsx',
  'pages/profiles/ProfilePickerPage.tsx',
  'pages/profiles/landing/LandingHeader.tsx',
  'pages/profiles/landing/LandingSearch.tsx',
  'pages/quests/QuestsPage.tsx',
  'pages/replay/ReplayPage.tsx',
  'pages/screener/ScreenerPage.tsx',
  'pages/tradeup/TradeUpPage.tsx',
])

/**
 * Legacy screens still carrying literal hex in inline style props (hero
 * gradients, rarity glow strings, Office scene art). Queued for H4/H5.
 */
const INLINE_HEX_ALLOWLIST = new Set([
  'components/armory/ArmoryOffersGrid.tsx',
  'components/armory/RotationHero.tsx',
  'components/collections/CollectionCard.tsx',
  'components/collections/CollectionDetailModal.tsx',
  'components/containers/ContainerOutcomeCard.tsx',
  'components/containers/ContainerTile.tsx',
  'components/inventory/InstanceDetailDrawer.tsx',
  'components/inventory/InventoryBundleCard.tsx',
  'components/inventory/InventoryPageHeader.tsx',
  'components/inventory/StickerCraftModal.tsx',
  'components/inventory/StickerSlotPreview.tsx',
  'components/news/MarketPulseHero.tsx',
  'components/news/NewsArticleModal.tsx',
  'components/office/OfficeHero.tsx',
  'components/office/OfficeScene.tsx',
  'components/portfolio/league/LeagueJoinedView.tsx',
  'components/quests/QuestsHero.tsx',
  'components/screener/ScreenerHero.tsx',
  'components/tradeup/TradeUpCandidatePanel.tsx',
  'components/tradeup/TradeUpRevealModal.tsx',
  'components/tradeup/TradeUpSlots.tsx',
  'components/ui/Avatar.tsx',
  'components/vault/SellCandidateList.tsx',
  'components/vault/VaultBuyNowModal.tsx',
  'components/vault/VaultCartLineRow.tsx',
  'components/vault/VaultInstanceList.tsx',
  'pages/booms/StickerBoomPage.tsx',
  'pages/credit/CreditPage.tsx',
  'pages/hallOfFame/HallOfFamePage.tsx',
  'pages/journal/JournalPage.tsx',
  'pages/network/NetworkPage.tsx',
  'pages/news/NewsroomPage.tsx',
  'pages/operator/OperatorPage.tsx',
  'pages/portfolio/PortfolioPage.tsx',
  'pages/predictions/PredictionsHero.tsx',
  'pages/replay/ReplayPage.tsx',
])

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
