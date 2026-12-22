import { describe, expect, it } from 'vitest'

import { prettySkuName } from './skuDisplay'

describe('prettySkuName', () => {
  it('never returns a raw numeric crate id as the primary label', () => {
    expect(prettySkuName('crate-4669')).toBe('Container #4669')
    expect(prettySkuName('crate-4090_stack')).toBe('Container #4090')
    expect(prettySkuName('key-1389_stack')).toBe('Key #1389')
    expect(prettySkuName('sticker-10369')).toBe('Sticker #10369')
  })

  it('formats readable skin slugs and acronyms', () => {
    expect(prettySkuName('skin-ak47-redline_ft_normal')).toBe('AK47 Redline')
    expect(prettySkuName('skin-awp-asiimov_ww_stattrak')).toBe('AWP Asiimov')
  })

  it('falls back safely for empty input', () => {
    expect(prettySkuName('')).toBe('Unknown item')
    expect(prettySkuName('unknown-xyz')).toBe('Unknown Xyz')
  })
})
