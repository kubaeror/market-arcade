import { expect, request, test as base, type APIRequestContext, type Page } from '@playwright/test'

const API_PORT = process.env.E2E_API_PORT ?? '8080'
export const API_BASE = (
  process.env.E2E_API_URL ?? `http://127.0.0.1:${API_PORT}`
).replace(/\/$/, '')
export const OPERATOR_KEY = process.env.E2E_OPERATOR_KEY ?? 'e2e-operator-key'

let nameCounter = 0

export function uniqueName(prefix = 'T'): string {
  nameCounter += 1
  const stamp = Date.now().toString(36).slice(-4)
  return `${prefix}-${stamp}${nameCounter}`.slice(0, 24)
}

export interface Trader {
  id: string
  name: string
  difficulty: 'casual' | 'standard' | 'hardcore'
}

export interface TraderOptions {
  name?: string
  difficulty?: 'casual' | 'standard' | 'hardcore'
  /** Seed starting funds via /api/test/funds (cents). */
  marketCents?: number
  vaultCents?: number
  /** Seed items via /api/test/items. */
  items?: Array<{ sku: string; quantity?: number; costBasisCents?: number; locked?: boolean }>
  /** Leave onboarding modal visible (default: mark it done for the profile). */
  onboarding?: boolean
  /** Initial route after selecting the profile (default `/market`; empty string = do not navigate). */
  goto?: string
}

export interface TestCtx {
  page: Page
  operator: APIRequestContext
  created: string[]
  createTrader: (options?: TraderOptions) => Promise<Trader>
  post: <T = unknown>(path: string, data?: unknown) => Promise<T>
  get: <T = unknown>(path: string) => Promise<T>
  testHelper: <T = unknown>(path: string, data: unknown) => Promise<T>
}

async function jsonOf<T>(response: { ok: () => boolean; status: () => number; text: () => Promise<string> }): Promise<T> {
  const text = await response.text()
  let body: unknown = null
  try {
    body = text ? JSON.parse(text) : null
  } catch {
    body = text
  }
  if (!response.ok()) {
    throw new Error(`HTTP ${response.status()}: ${typeof body === 'string' ? body : JSON.stringify(body)}`)
  }
  return body as T
}

export const test = base.extend<{ ctx: TestCtx }>({
  ctx: async ({ page }, provide) => {
    const operator = await request.newContext({
      baseURL: API_BASE,
      extraHTTPHeaders: { Authorization: `Bearer ${OPERATOR_KEY}` },
      timeout: 60_000,
    })
    const created: string[] = []

    // Clean up any active session left behind by an interrupted run so a new
    // profile can be created (only one active session is allowed per world).
    try {
      const profilesRes = await operator.get('/api/profiles')
      if (profilesRes.ok()) {
        const data = (await profilesRes.json()) as { active_session?: { profile_id?: string } | null }
        const activeId = data.active_session?.profile_id
        if (activeId) {
          await operator.post(`/api/operator/profiles/${activeId}/retire`, { data: {} })
        }
      }
    } catch {
      // Best-effort cleanup; the freshly started server normally has no session.
    }

    // API-only test setup can run for longer than the 30 s inactivity timeout
    // on loaded CI runners before the browser page loads and starts its own
    // heartbeat; keep the active session alive for the fixture lifetime.
    let heartbeatTimer: ReturnType<typeof setInterval> | undefined
    const startHeartbeat = () => {
      if (heartbeatTimer) return
      heartbeatTimer = setInterval(() => {
        void page.request
          .post('/api/session/heartbeat', { data: {}, timeout: 15_000 })
          .catch(() => {})
      }, 8_000)
    }

    const post = async <T,>(path: string, data: unknown = {}) => {
      const response = await page.request.post(path, { data, timeout: 60_000 })
      return jsonOf<T>(response)
    }
    const get = async <T,>(path: string) => {
      const response = await page.request.get(path, { timeout: 60_000 })
      return jsonOf<T>(response)
    }
    const testHelper = async <T,>(path: string, data: unknown) => {
      const body = (await post<T>(`/api/test${path}`, data)) as T
      return body
    }

    const createTrader = async (options: TraderOptions = {}): Promise<Trader> => {
      const opts = options
      const name = opts.name ?? uniqueName('T')
      const difficulty = opts.difficulty ?? 'casual'
      // End any active session in this browser context first (profile creation
      // is rejected while another session is active).
      try {
        await page.request.post('/api/session/leave', { data: {} })
      } catch {
        // ignore (no active session / 409)
      }
      const createdRes = await post<{ profile: Trader }>('/api/profiles', { name, difficulty })
      const profile = createdRes.profile
      created.push(profile.id)
      await post('/api/session/select', { profile_id: profile.id, replace: true })
      startHeartbeat()
      if (opts.marketCents) {
        await testHelper('/funds', {
          profile_id: profile.id,
          wallet: 'market',
          amount_cents: opts.marketCents,
        })
      }
      if (opts.vaultCents) {
        await testHelper('/funds', {
          profile_id: profile.id,
          wallet: 'vault',
          amount_cents: opts.vaultCents,
        })
      }
      for (const item of opts.items ?? []) {
        await testHelper('/items', {
          profile_id: profile.id,
          sku: item.sku,
          quantity: item.quantity ?? 1,
          ...(item.costBasisCents != null ? { cost_basis_cents: item.costBasisCents } : {}),
          ...(item.locked ? { locked: true } : {}),
        })
      }
      if (!opts.onboarding) {
        await page.addInitScript((profileId: string) => {
          try {
            window.localStorage.setItem(`vault_onboarding_done_${profileId}`, '1')
          } catch {
            // ignore storage failures
          }
        }, profile.id)
      }
      if (opts.goto !== '') {
        await page.goto(opts.goto ?? '/market')
        if (!opts.onboarding) {
          await expect(page.locator('header a[href="/market"]').first()).toBeVisible()
        }
      }
      return { id: profile.id, name: profile.name, difficulty: profile.difficulty }
    }

    const ctx: TestCtx = {
      page,
      operator,
      created,
      createTrader,
      post,
      get,
      testHelper,
    }

    await provide(ctx)

    if (heartbeatTimer) clearInterval(heartbeatTimer)
    for (const id of created) {
      try {
        await operator.post(`/api/operator/profiles/${id}/retire`, { data: {} })
      } catch {
        // Best-effort teardown.
      }
    }
    await operator.dispose()
  },
})

export { expect }

/** Navigate inside the authenticated app shell and wait for the header. */
export async function gotoShell(page: Page, path: string): Promise<void> {
  await page.goto(path)
  await expect(page.locator('header a[href="/market"]').first()).toBeVisible()
}

/** Dismiss a toast by title if present (keeps click targets unobstructed). */
export async function waitForToast(page: Page, text: string | RegExp): Promise<void> {
  await expect(page.getByRole('status').filter({ hasText: text }).first()).toBeVisible()
}

/**
 * Deterministic route readiness: waits for the lazy RouteSkeleton boundary,
 * page data skeletons, fonts and two animation frames to settle. Use instead
 * of fixed sleeps before axe/layout assertions.
 */
export async function waitForRouteReady(page: Page): Promise<void> {
  await expect(page.getByRole('status', { name: 'Loading page' })).toHaveCount(0)
  await expect(page.locator('.skeleton-shimmer')).toHaveCount(0)
  await page.evaluate(async () => {
    await document.fonts.ready
    await new Promise<void>((resolve) => {
      window.requestAnimationFrame(() => {
        window.requestAnimationFrame(() => resolve())
      })
    })
  })
}

/** Waits until the page has no horizontal document overflow (+1px tolerance). */
export async function expectNoHorizontalOverflow(page: Page, label: string): Promise<void> {
  const result = await page.evaluate(() => {
    const doc = document.documentElement
    const overflow = doc.scrollWidth - doc.clientWidth
    if (overflow <= 1) {
      return { overflow, offenders: [] as string[] }
    }
    const vw = doc.clientWidth
    const offenders: string[] = []
    for (const el of Array.from(document.querySelectorAll('body *'))) {
      const rect = el.getBoundingClientRect()
      if (rect.right <= vw + 0.5) continue
      let clipped = false
      for (let p = el.parentElement; p; p = p.parentElement) {
        const ox = getComputedStyle(p).overflowX
        if (ox === 'hidden' || ox === 'clip' || ox === 'auto' || ox === 'scroll') {
          clipped = true
          break
        }
      }
      if (clipped) continue
      const cls = typeof el.className === 'string' ? el.className.slice(0, 90) : ''
      offenders.push(
        `${el.tagName.toLowerCase()}.${cls} right=${Math.round(rect.right)} width=${Math.round(rect.width)}`,
      )
      if (offenders.length >= 8) break
    }
    return { overflow, offenders }
  })
  const detail = result.offenders.length > 0 ? `\nOffenders:\n${result.offenders.join('\n')}` : ''
  expect(result.overflow, `${label} overflows horizontally by ${result.overflow}px${detail}`).toBeLessThanOrEqual(1)
}
