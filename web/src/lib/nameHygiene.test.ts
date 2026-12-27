import fs from 'node:fs'
import path from 'node:path'
import { describe, expect, it } from 'vitest'

import {
  csvExportCell,
  exportItemName,
  formatInstanceRef,
  formatTechnicalIdTag,
  toCsv,
} from './exportSanitize'

const WEB_SRC = path.resolve(__dirname, '..')
const PLAYER_DIRS = ['components', 'pages']

/** Explicit allowlist for technical/fallback surfaces only. */
const SKU_DISPLAY_ALLOWLIST = new Set([
  // Container key labels fall back to a readable SKU formatter only when the
  // additive server `container_key_name` is absent.
  'components/inventory/InstanceOverviewTab.tsx',
])

function walkSourceFiles(dir: string, out: string[] = []): string[] {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name)
    if (entry.isDirectory()) {
      walkSourceFiles(full, out)
    } else if (entry.isFile() && /\.tsx$/.test(entry.name) && !/\.test\.tsx$/.test(entry.name)) {
      out.push(full)
    }
  }
  return out
}

function playerFiles(): Array<{ rel: string; content: string }> {
  const files: Array<{ rel: string; content: string }> = []
  for (const dir of PLAYER_DIRS) {
    for (const full of walkSourceFiles(path.join(WEB_SRC, dir))) {
      const rel = path.relative(WEB_SRC, full).split(path.sep).join('/')
      files.push({ rel, content: fs.readFileSync(full, 'utf8') })
    }
  }
  return files
}

/** Extracts template-literal interpolations inside aria-label attributes. */
function ariaTemplateInterpolations(content: string): string[] {
  const expressions: string[] = []
  const ariaPattern = /aria-label=\{`([\s\S]*?)`\}/g
  for (const match of content.matchAll(ariaPattern)) {
    const body = match[1]
    for (const expr of body.matchAll(/\$\{([^}]*)\}/g)) {
      expressions.push(expr[1])
    }
  }
  return expressions
}

describe('export sanitization helpers', () => {
  it('formats technical ids with explicit labels and compact instance refs', () => {
    expect(formatTechnicalIdTag('inst_ab12cd34ef56')).toBe('Instance ID: inst_ab12cd34ef56')
    expect(formatTechnicalIdTag('stk_00112233')).toBe('Stack ID: stk_00112233')
    expect(formatTechnicalIdTag('crate-4669_stack')).toBe('SKU: crate-4669_stack')
    expect(formatTechnicalIdTag('')).toBe('—')
    expect(formatInstanceRef('inst_ab12cd34ef56')).toBe('instance #ab12cd34')
  })

  it('resolves export item names from explicit names, catalog names, then safe fallback', () => {
    expect(exportItemName('crate-4669_stack', undefined, 'CS20 Case')).toBe('CS20 Case')
    expect(
      exportItemName('crate-4669_stack', new Map([['crate-4669_stack', 'CS20 Case']])),
    ).toBe('CS20 Case')
    expect(exportItemName('crate-4669_stack')).toBe('Container #4669')
    expect(exportItemName('')).toBe('Unknown item')
  })

  it('escapes CSV cells, guards formulas and joins rows with CRLF', () => {
    expect(csvExportCell('=SUM(A1:A2)')).toBe("'=SUM(A1:A2)")
    expect(csvExportCell('a,b')).toBe('"a,b"')
    expect(csvExportCell('say "hi"')).toBe('"say ""hi"""')
    expect(csvExportCell(-5, false)).toBe('-5')
    expect(toCsv(['a', 'b'], [['1', '2']])).toBe('a,b\r\n1,2')
  })
})

describe('player-facing name hygiene guard', () => {
  const files = playerFiles()

  it('does not call skuDisplayName directly in player JSX outside the allowlist', () => {
    const offenders: string[] = []
    for (const file of files) {
      if (SKU_DISPLAY_ALLOWLIST.has(file.rel)) {
        continue
      }
      if (/\bskuDisplayName\(/.test(file.content)) {
        offenders.push(file.rel)
      }
    }
    expect(offenders).toEqual([])
  })

  it('never puts raw item/instance ids as the sole aria-label interpolation', () => {
    const offenders: string[] = []
    for (const file of files) {
      for (const expr of ariaTemplateInterpolations(file.content)) {
        const hasRawId = /\b(?:instance\.id|instance_id|item_id|itemId|instanceId)\b/.test(expr)
        if (!hasRawId) {
          continue
        }
        const safeWrapper = /\b(?:shortRef|shortInstanceRef|formatTechnicalIdTag|formatInstanceRef)\s*\(/.test(expr)
        const hasReadableFallback = /displayName|itemName|\.name\b/.test(expr)
        const isSelectedStateOnly = /selected\s*\?/.test(expr)
        if (!safeWrapper && !hasReadableFallback && !isSelectedStateOnly) {
          offenders.push(`${file.rel}: ${expr.trim()}`)
        }
      }
    }
    expect(offenders).toEqual([])
  })

  it('does not render bare raw sku/id expressions as sole JSX text', () => {
    const offenders: string[] = []
    const bareExpression =
      />\s*\{(?:[a-zA-Z_$][\w$]*\.)?(?:sku|instance_id|item_id|itemId)\}\s*</
    for (const file of files) {
      if (bareExpression.test(file.content)) {
        offenders.push(file.rel)
      }
    }
    expect(offenders).toEqual([])
  })
})
