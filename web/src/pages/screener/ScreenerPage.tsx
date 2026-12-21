import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useNavigate } from 'react-router-dom'
import {
  BellRing,
  ChevronLeft,
  ChevronRight,
  Columns3,
  Filter,
  Layers,
  ListPlus,
  Plus,
  RefreshCw,
  RotateCcw,
  Save,
  Search,
  ShoppingBasket,
  Trash2,
  X,
} from 'lucide-react'

import type {
  SavedScreen,
  ScreenerColumnId,
  ScreenerConfig,
  ScreenerCondition,
  ScreenerFieldId,
  ScreenerLogic,
  ScreenerOperator,
  ScreenerRow,
} from '../../lib/screener'
import {
  SCREENER_COLUMNS,
  SCREENER_FIELDS,
  SCREENER_OPERATORS,
  alertsStorageKey,
  buildScreenerRows,
  computeScreenAlerts,
  defaultScreenerConfig,
  evaluateScreen,
  screensStorageKey,
  type AlertState,
} from '../../lib/screener'
import { useBasket } from '../../context/BasketContext'
import { useMe } from '../../hooks/queries'
import { useScreenerData } from '../../hooks/screenerQueries'
import { readJson, writeJson } from '../../lib/storage'
import { cn } from '../../lib/cn'
import {
  formatPercentBps,
  formatQty,
  formatUsd,
  humanizeKey,
} from '../../lib/format'
import { Badge } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { ItemImage } from '../../components/ui/ItemImage'
import { SearchInput } from '../../components/ui/SearchInput'
import { Select } from '../../components/ui/Select'
import { SkeletonRows } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState } from '../../components/ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../../components/ui/Table'
import { useToast } from '../../components/ui/ToastContext'
import { ChangeBadge } from '../../components/ui/Usd'

const PAGE_SIZE = 50

function newConditionId(): string {
  return `cond_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 7)}`
}

function cloneConfig(config: ScreenerConfig): ScreenerConfig {
  return {
    logic: config.logic,
    columns: [...config.columns],
    conditions: config.conditions.map((condition) => ({ ...condition })),
  }
}

function conditionSummary(condition: ScreenerCondition): string {
  const field = SCREENER_FIELDS.find((entry) => entry.id === condition.field)
  const op = SCREENER_OPERATORS.find((entry) => entry.id === condition.op)
  const unit = field?.unit ? ` ${field.unit}` : ''
  return `${field?.label ?? condition.field} ${op?.label ?? condition.op} ${condition.value}${unit}`
}

export function ScreenerPage() {
  const me = useMe(true)
  const dataQuery = useScreenerData(true)
  const basket = useBasket()
  const navigate = useNavigate()
  const toast = useToast()

  const profileId = me.data?.id ?? ''
  const [config, setConfig] = useState<ScreenerConfig>(() => defaultScreenerConfig())
  const [screens, setScreens] = useState<SavedScreen[]>([])
  const [screensProfile, setScreensProfile] = useState<string | null>(null)
  const [screenName, setScreenName] = useState('')
  const [alertOnSave, setAlertOnSave] = useState(true)
  const [selectedSkus, setSelectedSkus] = useState<string[]>([])
  const [page, setPage] = useState(1)
  const [search, setSearch] = useState('')
  const [newScreenAlerts, setNewScreenAlerts] = useState<
    Array<{ screenId: string; screenName: string; newSkus: string[] }>
  >([])
  const [showColumns, setShowColumns] = useState(false)
  const alertStateRef = useRef<AlertState>({ seenByScreen: {} })

  const rows: ScreenerRow[] = useMemo(() => {
    const data = dataQuery.data
    if (!data) return []
    return buildScreenerRows(data.marketItems, data.consensus.items, data.intake)
  }, [dataQuery.data])

  // Load profile-scoped saved screens + alert state.
  useEffect(() => {
    if (!profileId) return
    if (screensProfile === profileId) return
    const stored = readJson<SavedScreen[]>(screensStorageKey(profileId), [])
    setScreens(stored)
    setScreensProfile(profileId)
    const alerts = readJson<AlertState>(alertsStorageKey(profileId), { seenByScreen: {} })
    alertStateRef.current = alerts && typeof alerts.seenByScreen === 'object' ? alerts : { seenByScreen: {} }
    setNewScreenAlerts([])
    setSelectedSkus([])
    setPage(1)
  }, [profileId, screensProfile])

  const persistScreens = useCallback(
    (next: SavedScreen[]) => {
      setScreens(next)
      if (profileId) {
        writeJson(screensStorageKey(profileId), next)
      }
    },
    [profileId],
  )

  // Evaluate saved-screen alerts whenever the polled dataset or screens change.
  useEffect(() => {
    if (!profileId || screensProfile !== profileId || rows.length === 0) {
      return
    }
    const result = computeScreenAlerts(rows, screens, alertStateRef.current)
    alertStateRef.current = result.nextState
    writeJson(alertsStorageKey(profileId), result.nextState)
    if (result.alerts.length > 0) {
      setNewScreenAlerts((current) => {
        const merged = [...current]
        for (const alert of result.alerts) {
          const existing = merged.find((entry) => entry.screenId === alert.screenId)
          if (existing) {
            existing.newSkus = [...new Set([...existing.newSkus, ...alert.newSkus])]
          } else {
            merged.push(alert)
          }
        }
        return merged
      })
      toast.info(
        result.alerts
          .map((alert) => `${alert.screenName}: ${alert.newSkus.length} new match${alert.newSkus.length === 1 ? '' : 'es'}`)
          .join(' · '),
        'Screener alert',
      )
    }
  }, [rows, screens, profileId, screensProfile, toast])

  const filtered = useMemo(() => {
    const matched = evaluateScreen(rows, config)
    const needle = search.trim().toLowerCase()
    if (!needle) return matched
    return matched.filter((row) =>
      `${row.name} ${row.sku} ${row.category_name} ${row.rarity_name}`.toLowerCase().includes(needle),
    )
  }, [rows, config, search])

  const totalPages = Math.max(1, Math.ceil(filtered.length / PAGE_SIZE))
  const currentPage = Math.min(page, totalPages)
  const pageRows = filtered.slice((currentPage - 1) * PAGE_SIZE, currentPage * PAGE_SIZE)

  useEffect(() => {
    setPage(1)
  }, [config.logic, config.conditions, search])

  const selectedSet = useMemo(() => new Set(selectedSkus), [selectedSkus])
  const activeColumns = useMemo(() => {
    const set = new Set(config.columns)
    return SCREENER_COLUMNS.filter((column) => set.has(column.id))
  }, [config.columns])

  const updateConfig = (updater: (current: ScreenerConfig) => ScreenerConfig) => {
    setConfig((current) => updater(cloneConfig(current)))
  }

  const addCondition = () => {
    updateConfig((current) => ({
      ...current,
      conditions: [
        ...current.conditions,
        {
          id: newConditionId(),
          field: 'spread_bps',
          op: 'gte',
          value: '800',
        },
      ],
    }))
  }

  const updateCondition = (id: string, patch: Partial<ScreenerCondition>) => {
    updateConfig((current) => ({
      ...current,
      conditions: current.conditions.map((condition) =>
        condition.id === id ? { ...condition, ...patch } : condition,
      ),
    }))
  }

  const removeCondition = (id: string) => {
    updateConfig((current) => ({
      ...current,
      conditions: current.conditions.filter((condition) => condition.id !== id),
    }))
  }

  const toggleColumn = (columnId: ScreenerColumnId) => {
    updateConfig((current) => ({
      ...current,
      columns: current.columns.includes(columnId)
        ? current.columns.filter((entry) => entry !== columnId)
        : [...current.columns, columnId],
    }))
  }

  const saveScreen = () => {
    const name = screenName.trim()
    if (!name) {
      toast.error('Enter a name for this screen before saving.', 'Save screen')
      return
    }
    if (profileId && screensProfile !== profileId) {
      toast.error('Profile is still loading — try again.', 'Save screen')
      return
    }
    const now = Date.now()
    const screen: SavedScreen = {
      id: `scr_${now.toString(36)}_${Math.random().toString(36).slice(2, 6)}`,
      name,
      config: cloneConfig(config),
      alertEnabled: alertOnSave,
      createdAt: now,
      updatedAt: now,
    }
    persistScreens([...screens, screen])
    setScreenName('')
    toast.success(
      `Saved screen “${name}”${screen.alertEnabled ? ' with new-match alerts enabled' : ''}.`,
      'Screen saved',
    )
  }

  const overwriteScreen = (id: string) => {
    persistScreens(
      screens.map((screen) =>
        screen.id === id
          ? { ...screen, config: cloneConfig(config), updatedAt: Date.now() }
          : screen,
      ),
    )
    toast.success('Saved screen updated with the current conditions and columns.', 'Screen updated')
  }

  const loadScreen = (screen: SavedScreen) => {
    setConfig(cloneConfig(screen.config))
    toast.info(`Loaded saved screen “${screen.name}”.`, 'Screen loaded')
  }

  const toggleAlert = (id: string) => {
    const next = screens.map((screen) =>
      screen.id === id
        ? { ...screen, alertEnabled: !screen.alertEnabled, updatedAt: Date.now() }
        : screen,
    )
    persistScreens(next)
  }

  const deleteScreen = (screen: SavedScreen) => {
    persistScreens(screens.filter((entry) => entry.id !== screen.id))
    toast.info(`Deleted saved screen “${screen.name}”.`, 'Screen deleted')
  }

  const toggleRow = (sku: string) => {
    setSelectedSkus((current) =>
      current.includes(sku) ? current.filter((entry) => entry !== sku) : [...current, sku],
    )
  }

  const pageAllSelected =
    pageRows.length > 0 && pageRows.every((row) => selectedSet.has(row.sku))
  const togglePage = () => {
    if (pageAllSelected) {
      const pageSet = new Set(pageRows.map((row) => row.sku))
      setSelectedSkus((current) => current.filter((sku) => !pageSet.has(sku)))
    } else {
      setSelectedSkus((current) => [
        ...new Set([...current, ...pageRows.map((row) => row.sku)]),
      ])
    }
  }

  const selectedRows = useMemo(() => {
    const bySku = new Map(rows.map((row) => [row.sku, row]))
    return selectedSkus
      .map((sku) => bySku.get(sku))
      .filter((row): row is ScreenerRow => Boolean(row))
  }, [rows, selectedSkus])

  const addSelectedToBasket = () => {
    if (selectedRows.length === 0) return
    const remaining = Math.max(0, 10 - basket.count)
    const toAdd = selectedRows.slice(0, remaining)
    for (const row of toAdd) {
      basket.addItem(
        {
          sku: row.sku,
          name: row.name,
          image: row.image,
          rarityColor: row.rarity_color,
        },
        {
          kind: 'limit',
          side: 'buy',
          sku: row.sku,
          price_cents: row.price_cents ?? row.reference_price_cents,
          qty: 1,
        },
      )
    }
    if (toAdd.length < selectedRows.length) {
      toast.info(
        `Added ${toAdd.length} legs — basket limit is 10 (existing ${basket.count}, ${selectedRows.length - toAdd.length} skipped).`,
        'Basket limit',
      )
    } else {
      toast.success(
        `Added ${toAdd.length} selected SKU${toAdd.length === 1 ? '' : 's'} as limit buy legs to the basket.`,
        'Added to basket',
      )
    }
    setSelectedSkus([])
  }

  const createLadderFromSelection = () => {
    if (selectedRows.length === 0) return
    const first = selectedRows[0]
    navigate(
      `/market/${encodeURIComponent(first.sku)}?ticket=ladder&side=buy&from=screener`,
    )
    toast.info(
      selectedRows.length > 1
        ? `Opening the ladder ticket for ${first.name}. Configure steps and distribution in the Market ticket; repeat for other selected rows.`
        : `Opening the ladder ticket for ${first.name}.`,
      'Create ladder',
    )
  }

  const resetConfig = () => {
    setConfig(defaultScreenerConfig())
  }

  if (me.isLoading && !me.data) {
    return (
      <div className="mx-auto max-w-[1520px] px-4 py-5 lg:px-6">
        <div className="panel-surface h-32 animate-pulse" />
      </div>
    )
  }

  const data = dataQuery.data
  const marketCount = data?.marketItems.length ?? 0
  const consensusCount = data?.consensus.items.length ?? 0
  const fetchedAt = data?.consensus.world_time_ms ?? 0

  return (
    <div className="mx-auto max-w-[1520px] space-y-4 px-4 py-4 lg:px-6 lg:py-5">
      <section className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              'radial-gradient(60% 120% at 4% 0%, rgba(57,208,195,0.14), transparent 58%), radial-gradient(50% 110% at 96% 0%, rgba(245,196,81,0.11), transparent 62%), linear-gradient(125deg, #12171f 0%, #0d1117 62%, #12171f 100%)',
          }}
        />
        <div className="relative flex flex-wrap items-start justify-between gap-4 p-4 lg:p-5">
          <div className="flex items-start gap-3.5">
            <span className="flex size-11 shrink-0 items-center justify-center rounded-2xl border border-cyan/35 bg-cyan/10 text-cyan shadow-[0_0_28px_-10px_rgba(57,208,195,0.8)]">
              <Filter className="size-5" aria-hidden />
            </span>
            <div>
              <p className="micro-label text-cyan/80">Market / VAULT730 Screener</p>
              <h1 className="mt-1 font-display text-xl font-bold tracking-tight text-text sm:text-2xl">
                Screen the whole catalog on your own terms.
              </h1>
              <p className="mt-1 max-w-3xl text-xs leading-relaxed text-text2">
                Configurable columns, AND/OR conditions over discounts, spreads, demand, Vault intake,
                momentum and analyst consensus. Save named screens per profile with in-app new-match
                alerts evaluated on poll, then send selected rows to the basket or a ladder ticket.
              </p>
              <div className="mt-2 flex flex-wrap items-center gap-1.5">
                <Badge tone="cyan" mono>
                  {marketCount} SKUs
                </Badge>
                <Badge tone="gold" mono>
                  {consensusCount} consensus rows
                </Badge>
                <Badge tone="neutral">Read-only query layer · server-computed values</Badge>
                {fetchedAt > 0 && (
                  <span className="num text-[10px] text-text3">
                    snapshot world ms {fetchedAt}
                  </span>
                )}
              </div>
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Button
              variant="secondary"
              size="sm"
              onClick={() => void dataQuery.refetch()}
              loading={dataQuery.isFetching}
              leftIcon={<RefreshCw className="size-3.5" />}
            >
              Refresh data
            </Button>
          </div>
        </div>
      </section>

      <div className="grid gap-4 xl:grid-cols-[360px_minmax(0,1fr)] xl:items-start">
        <div className="space-y-4">
          <section className="panel-surface overflow-hidden">
            <header className="flex items-center justify-between gap-2 border-b border-line px-4 py-3">
              <div>
                <h2 className="font-display text-sm font-semibold text-text">Conditions</h2>
                <p className="text-[11px] text-text3">Combine filters with AND / OR</p>
              </div>
              <div className="inline-flex rounded-control border border-line bg-bg/50 p-0.5" role="group" aria-label="Condition logic">
                {(['and', 'or'] as ScreenerLogic[]).map((logic) => (
                  <button
                    key={logic}
                    type="button"
                    aria-pressed={config.logic === logic}
                    onClick={() => updateConfig((current) => ({ ...current, logic }))}
                    className={cn(
                      'h-7 rounded-[8px] px-2.5 font-display text-[11px] font-semibold uppercase transition-colors',
                      config.logic === logic ? 'bg-raised2 text-text' : 'text-text3 hover:text-text2',
                    )}
                  >
                    {logic}
                  </button>
                ))}
              </div>
            </header>
            <div className="space-y-2.5 p-3.5">
              {config.conditions.length === 0 ? (
                <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-[11px] text-text3">
                  No conditions yet — all {rows.length} SKUs are shown. Add a condition such as
                  spread ≥ 800 bps or intake = open.
                </p>
              ) : (
                config.conditions.map((condition, index) => {
                  const fieldDef = SCREENER_FIELDS.find((entry) => entry.id === condition.field)
                  return (
                    <div
                      key={condition.id}
                      className="rounded-card border border-line bg-bg/40 p-2.5"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="text-[10px] font-semibold tracking-wide text-text3 uppercase">
                          {config.logic === 'and' ? 'AND' : 'OR'} condition {index + 1}
                        </span>
                        <button
                          type="button"
                          aria-label={`Remove condition ${index + 1}`}
                          onClick={() => removeCondition(condition.id)}
                          className="rounded p-0.5 text-text3 hover:text-loss"
                        >
                          <X className="size-3.5" />
                        </button>
                      </div>
                      <div className="mt-2 grid gap-2 sm:grid-cols-[minmax(0,1.2fr)_76px_minmax(0,0.8fr)]">
                        <Select
                          value={condition.field}
                          onChange={(value) =>
                            updateCondition(condition.id, {
                              field: value as ScreenerFieldId,
                              op:
                                SCREENER_FIELDS.find((entry) => entry.id === value)?.kind === 'text'
                                  ? 'contains'
                                  : 'gte',
                            })
                          }
                          size="sm"
                          options={SCREENER_FIELDS.map((entry) => ({
                            value: entry.id,
                            label: entry.label,
                          }))}
                          aria-label="Condition field"
                        />
                        <Select
                          value={condition.op}
                          onChange={(value) =>
                            updateCondition(condition.id, { op: value as ScreenerOperator })
                          }
                          size="sm"
                          options={SCREENER_OPERATORS.map((entry) => ({
                            value: entry.id,
                            label: entry.label,
                          }))}
                          aria-label="Condition operator"
                        />
                        <input
                          type="text"
                          value={condition.value}
                          onChange={(event) =>
                            updateCondition(condition.id, { value: event.target.value })
                          }
                          placeholder={fieldDef?.unit ? fieldDef.unit : 'value'}
                          className="num h-8 w-full rounded-control border border-line bg-bg/70 px-2.5 text-xs text-text outline-none placeholder:text-text3 focus:border-cyan/50"
                          aria-label={`Value for condition ${index + 1}`}
                        />
                      </div>
                      <p className="mt-1 text-[10px] text-text3">
                        {conditionSummary(condition)}
                        {fieldDef?.kind === 'number' && fieldDef.unit === 'bps'
                          ? ' (basis points; 800 bps = 8.00%)'
                          : ''}
                      </p>
                    </div>
                  )
                })
              )}
              <div className="flex flex-wrap gap-2">
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={addCondition}
                  leftIcon={<Plus className="size-3.5" />}
                >
                  Add condition
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={resetConfig}
                  leftIcon={<RotateCcw className="size-3.5" />}
                >
                  Reset builder
                </Button>
              </div>
              <div className="rounded-card border border-line bg-bg/35 px-3 py-2 text-[11px] text-text2">
                Matches: <span className="num font-semibold text-text">{filtered.length}</span> of{' '}
                <span className="num">{rows.length}</span> SKUs
              </div>
            </div>
          </section>

          <section className="panel-surface overflow-hidden">
            <header className="flex items-center justify-between gap-2 border-b border-line px-4 py-3">
              <div>
                <h2 className="font-display text-sm font-semibold text-text">Columns</h2>
                <p className="text-[11px] text-text3">Choose table columns</p>
              </div>
              <Button
                variant="ghost"
                size="xs"
                onClick={() => setShowColumns((value) => !value)}
                leftIcon={<Columns3 className="size-3.5" />}
              >
                {showColumns ? 'Hide' : 'Show'}
              </Button>
            </header>
            {showColumns && (
              <div className="grid gap-1.5 p-3.5 sm:grid-cols-2">
                {SCREENER_COLUMNS.map((column) => {
                  const checked = config.columns.includes(column.id)
                  return (
                    <label
                      key={column.id}
                      className="flex cursor-pointer items-start gap-2 rounded-lg border border-line bg-bg/35 px-2.5 py-1.5 text-[11px] text-text2"
                      title={column.hint}
                    >
                      <input
                        type="checkbox"
                        checked={checked}
                        onChange={() => toggleColumn(column.id)}
                        className="mt-0.5 size-3.5 accent-cyan"
                      />
                      <span>{column.label}</span>
                    </label>
                  )
                })}
              </div>
            )}
            {!showColumns && (
              <div className="flex flex-wrap gap-1.5 p-3.5">
                {activeColumns.length === 0 ? (
                  <span className="text-[11px] text-text3">No extra columns selected.</span>
                ) : (
                  activeColumns.map((column) => (
                    <Badge key={column.id} tone="outline" className="text-[10px]">
                      {column.label}
                    </Badge>
                  ))
                )}
              </div>
            )}
          </section>

          <section className="panel-surface overflow-hidden">
            <header className="border-b border-line px-4 py-3">
              <h2 className="font-display text-sm font-semibold text-text">Saved screens &amp; alerts</h2>
              <p className="text-[11px] text-text3">
                Stored per profile in this browser · alerts evaluate on poll and refresh
              </p>
            </header>
            <div className="space-y-3 p-3.5">
              <div className="space-y-2">
                <input
                  type="text"
                  value={screenName}
                  onChange={(event) => setScreenName(event.target.value)}
                  placeholder="Screen name (e.g. Vault Open Discounts)"
                  className="h-9 w-full rounded-control border border-line bg-bg/70 px-3 text-xs text-text outline-none placeholder:text-text3 focus:border-cyan/50"
                  aria-label="New saved screen name"
                />
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <label className="flex items-center gap-1.5 text-[11px] text-text2">
                    <input
                      type="checkbox"
                      checked={alertOnSave}
                      onChange={(event) => setAlertOnSave(event.target.checked)}
                      className="size-3.5 accent-gold"
                    />
                    Alert on new matches
                  </label>
                  <Button
                    variant="primary"
                    size="sm"
                    onClick={saveScreen}
                    leftIcon={<Save className="size-3.5" />}
                  >
                    Save screen
                  </Button>
                </div>
                <p className="text-[10px] text-text3">
                  {config.conditions.length} condition{config.conditions.length === 1 ? '' : 's'} ·{' '}
                  {config.columns.length} column{config.columns.length === 1 ? '' : 's'} · logic{' '}
                  {config.logic.toUpperCase()}
                </p>
              </div>
              {screens.length === 0 ? (
                <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-[11px] text-text3">
                  No saved screens yet. Build conditions above, give the screen a name and save it.
                </p>
              ) : (
                <ul className="space-y-2">
                  {screens.map((screen) => {
                    const matchedCount = evaluateScreen(rows, screen.config).length
                    return (
                      <li
                        key={screen.id}
                        className="rounded-card border border-line bg-bg/40 p-2.5 text-[11px]"
                      >
                        <div className="flex flex-wrap items-start justify-between gap-2">
                          <div className="min-w-0">
                            <p className="truncate font-display text-xs font-semibold text-text">
                              {screen.name}
                            </p>
                            <p className="num mt-0.5 text-[10px] text-text3">
                              {screen.config.conditions.length === 0
                                ? 'All SKUs'
                                : `${screen.config.logic.toUpperCase()} · ${screen.config.conditions.map(conditionSummary).join(' · ')}`}
                            </p>
                          </div>
                          <Badge tone={matchedCount > 0 ? 'cyan' : 'neutral'} mono>
                            {matchedCount} match{matchedCount === 1 ? '' : 'es'}
                          </Badge>
                        </div>
                        <div className="mt-2 flex flex-wrap items-center gap-1.5">
                          <Button variant="secondary" size="xs" onClick={() => loadScreen(screen)}>
                            Load
                          </Button>
                          <Button variant="ghost" size="xs" onClick={() => overwriteScreen(screen.id)}>
                            Update
                          </Button>
                          <button
                            type="button"
                            onClick={() => toggleAlert(screen.id)}
                            aria-pressed={screen.alertEnabled}
                            className={cn(
                              'inline-flex h-7 items-center gap-1 rounded-lg border px-2 text-[10px] font-medium transition-colors',
                              screen.alertEnabled
                                ? 'border-gold/40 bg-gold/12 text-gold'
                                : 'border-line bg-white/4 text-text3 hover:text-text2',
                            )}
                            title="Toggle new-match alert for this saved screen"
                          >
                            <BellRing className="size-3" aria-hidden />
                            {screen.alertEnabled ? 'Alert on' : 'Alert off'}
                          </button>
                          <button
                            type="button"
                            onClick={() => deleteScreen(screen)}
                            aria-label={`Delete saved screen ${screen.name}`}
                            className="ml-auto rounded p-1 text-text3 hover:text-loss"
                          >
                            <Trash2 className="size-3.5" />
                          </button>
                        </div>
                      </li>
                    )
                  })}
                </ul>
              )}
            </div>
          </section>
        </div>

        <div className="min-w-0 space-y-3">
          {newScreenAlerts.length > 0 && (
            <div className="space-y-2">
              {newScreenAlerts.map((alert) => (
                <div
                  key={alert.screenId}
                  role="status"
                  className="flex items-start justify-between gap-3 rounded-panel border border-gold/35 bg-gold/[0.07] px-4 py-3 text-xs"
                >
                  <div className="min-w-0">
                    <p className="flex items-center gap-1.5 font-display font-semibold text-gold">
                      <BellRing className="size-3.5" aria-hidden /> New matches for “{alert.screenName}”
                    </p>
                    <p className="mt-1 break-words text-text2">
                      {alert.newSkus.slice(0, 8).map((sku) => (
                        <button
                          key={sku}
                          type="button"
                          className="num mr-1.5 text-cyan hover:underline"
                          onClick={() => setSearch(sku)}
                        >
                          {sku}
                        </button>
                      ))}
                      {alert.newSkus.length > 8 && ` +${alert.newSkus.length - 8} more`}
                    </p>
                  </div>
                  <button
                    type="button"
                    aria-label="Dismiss alert"
                    onClick={() =>
                      setNewScreenAlerts((current) =>
                        current.filter((entry) => entry.screenId !== alert.screenId),
                      )
                    }
                    className="rounded p-0.5 text-text3 hover:text-text"
                  >
                    <X className="size-4" />
                  </button>
                </div>
              ))}
            </div>
          )}

          <section className="panel-surface overflow-hidden">
            <header className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-3">
              <div>
                <h2 className="font-display text-sm font-semibold text-text">Results</h2>
                <p className="text-[11px] text-text3">
                  {filtered.length} matching SKUs · page {currentPage} of {totalPages}
                  {dataQuery.isFetching ? ' · refreshing…' : ''}
                </p>
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <SearchInput
                  value={search}
                  onChange={setSearch}
                  placeholder="Filter results by name or SKU…"
                  inputSize="sm"
                  containerClassName="w-56"
                />
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => void dataQuery.refetch()}
                  loading={dataQuery.isFetching}
                  leftIcon={<RefreshCw className="size-3.5" />}
                >
                  Refresh
                </Button>
              </div>
            </header>

            {dataQuery.isLoading && !data ? (
              <div className="p-4">
                <SkeletonRows rows={10} />
              </div>
            ) : dataQuery.isError && !data ? (
              <div className="p-4">
                <ErrorState
                  error={dataQuery.error}
                  title="Screener data unavailable"
                  onRetry={() => void dataQuery.refetch()}
                  compact
                />
              </div>
            ) : (
              <>
                <div className="flex flex-wrap items-center justify-between gap-2 border-b border-line bg-bg/35 px-4 py-2.5 text-[11px]">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <Badge
                      tone={selectedSkus.length > 0 ? 'cyan' : 'neutral'}
                      mono
                    >
                      {selectedSkus.length} selected
                    </Badge>
                    {selectedSkus.length > 0 && (
                      <>
                        <Button
                          variant="market"
                          size="xs"
                          onClick={addSelectedToBasket}
                          leftIcon={<ShoppingBasket className="size-3.5" />}
                        >
                          Add to basket
                        </Button>
                        <Button
                          variant="secondary"
                          size="xs"
                          onClick={createLadderFromSelection}
                          leftIcon={<Layers className="size-3.5" />}
                        >
                          Create ladder
                        </Button>
                        <Button
                          variant="ghost"
                          size="xs"
                          onClick={() => setSelectedSkus([])}
                        >
                          Clear
                        </Button>
                      </>
                    )}
                  </div>
                  <span className="flex items-center gap-1.5 text-[10px] text-text3">
                    <ListPlus className="size-3.5" aria-hidden /> Basket has {basket.count}/
                    10 legs · ladder opens the Market ticket
                  </span>
                </div>

                {filtered.length === 0 ? (
                  <div className="p-4">
                    <EmptyState
                      icon={<Search className="size-5" />}
                      title="No SKUs match these conditions"
                      description="Loosen a threshold, switch AND to OR, clear the text filter, or load a different saved screen."
                      action={
                        <Button variant="secondary" size="sm" onClick={resetConfig}>
                          Reset conditions
                        </Button>
                      }
                    />
                  </div>
                ) : (
                  <>
                    <Table>
                      <THead>
                        <TR>
                          <TH className="w-8">
                            <input
                              type="checkbox"
                              checked={pageAllSelected}
                              onChange={togglePage}
                              aria-label="Select all rows on this page"
                              className="size-3.5 accent-cyan"
                            />
                          </TH>
                          <TH>Item</TH>
                          {activeColumns.map((column) => (
                            <TH
                              key={column.id}
                              className={cn(
                                column.numeric ? 'text-right' : '',
                                'whitespace-nowrap',
                              )}
                              title={column.hint}
                            >
                              {column.label}
                            </TH>
                          ))}
                        </TR>
                      </THead>
                      <TBody>
                        {pageRows.map((row) => (
                          <TR
                            key={row.sku}
                            className={cn(selectedSet.has(row.sku) && 'bg-cyan/[0.045]')}
                          >
                            <TD>
                              <input
                                type="checkbox"
                                checked={selectedSet.has(row.sku)}
                                onChange={() => toggleRow(row.sku)}
                                aria-label={`Select ${row.name}`}
                                className="size-3.5 accent-cyan"
                              />
                            </TD>
                            <TD>
                              <div className="flex items-center gap-2.5">
                                <ItemImage
                                  image={row.image}
                                  alt={row.name}
                                  className="size-9 shrink-0 rounded-lg border border-line/60 bg-bg/50"
                                />
                                <div className="min-w-0">
                                  <p className="max-w-[220px] truncate text-xs font-medium text-text" title={row.name}>
                                    {row.name}
                                  </p>
                                  <div className="mt-0.5 flex flex-wrap items-center gap-1.5 text-[10px] text-text3">
                                    <span
                                      className="rounded-full px-1.5 py-0.5"
                                      style={{
                                        color: row.rarity_color,
                                        backgroundColor: `${row.rarity_color}18`,
                                      }}
                                    >
                                      {row.rarity_name}
                                    </span>
                                    <span>{row.category_name}</span>
                                  </div>
                                  <span className="num block max-w-[200px] truncate text-[9px] text-text3">
                                    {row.sku}
                                  </span>
                                </div>
                              </div>
                            </TD>
                            {activeColumns.map((column) => (
                              <TD
                                key={column.id}
                                className={cn(
                                  column.numeric ? 'num text-right whitespace-nowrap' : 'whitespace-nowrap',
                                )}
                              >
                                <ScreenerCell column={column.id} row={row} />
                              </TD>
                            ))}
                          </TR>
                        ))}
                      </TBody>
                    </Table>
                    <div className="flex flex-wrap items-center justify-between gap-2 border-t border-line px-4 py-3">
                      <p className="text-[11px] text-text3">
                        Showing {(currentPage - 1) * PAGE_SIZE + 1}–
                        {Math.min(currentPage * PAGE_SIZE, filtered.length)} of {filtered.length} ·{' '}
                        {formatQty(rows.length)} SKUs scanned · saved screens &amp; alerts stay on
                        this profile in this browser
                      </p>
                      <div className="flex items-center gap-2">
                        <Button
                          variant="secondary"
                          size="sm"
                          onClick={() => setPage((value) => Math.max(1, value - 1))}
                          disabled={currentPage <= 1}
                          leftIcon={<ChevronLeft className="size-3.5" />}
                        >
                          Prev
                        </Button>
                        <span className="num text-xs text-text2">
                          {currentPage} / {totalPages}
                        </span>
                        <Button
                          variant="secondary"
                          size="sm"
                          onClick={() => setPage((value) => Math.min(totalPages, value + 1))}
                          disabled={currentPage >= totalPages}
                          rightIcon={<ChevronRight className="size-3.5" />}
                        >
                          Next
                        </Button>
                      </div>
                    </div>
                  </>
                )}
              </>
            )}
          </section>
        </div>
      </div>
    </div>
  )
}

function ScreenerCell({ column, row }: { column: ScreenerColumnId; row: ScreenerRow }) {
  switch (column) {
    case 'price':
      return <span>{row.price_cents != null ? formatUsd(row.price_cents) : '—'}</span>
    case 'vs_reference':
      return row.discount_vs_reference_bps != null ? (
        <span className={row.discount_vs_reference_bps > 0 ? 'text-profit' : 'text-loss'}>
          {formatPercentBps(row.discount_vs_reference_bps)}
        </span>
      ) : (
        <span className="text-text3">—</span>
      )
    case 'spread':
      return row.spread_bps != null ? (
        <span className="text-text2">{formatPercentBps(row.spread_bps, { signed: false })}</span>
      ) : (
        <span className="text-text3">—</span>
      )
    case 'fvm':
      return <span>{formatUsd(row.fvm_cents)}</span>
    case 'change_24h':
      return row.change_24h_bps != null ? (
        <ChangeBadge bps={row.change_24h_bps} compact />
      ) : (
        <span className="text-text3">—</span>
      )
    case 'change_7d':
      return row.change_7d_bps != null ? (
        <ChangeBadge bps={row.change_7d_bps} compact />
      ) : (
        <span className="text-text3">—</span>
      )
    case 'volume':
      return <span>{formatUsd(row.volume_24h_gross_cents)}</span>
    case 'demand':
      return (
        <Badge
          tone={
            row.demand_label === 'heating'
              ? 'warn'
              : row.demand_label === 'cooling'
                ? 'info'
                : 'neutral'
          }
        >
          {humanizeKey(row.demand_label)}
        </Badge>
      )
    case 'intake':
      return (
        <Badge
          tone={
            row.intake_state === 'open'
              ? 'profit'
              : row.intake_state === 'limited'
                ? 'warn'
                : row.intake_state === 'full'
                  ? 'loss'
                  : row.intake_state === 'reopening'
                    ? 'cyan'
                    : 'neutral'
          }
        >
          {humanizeKey(row.intake_state)}
        </Badge>
      )
    case 'consensus_target':
      return row.consensus_median_target_cents != null ? (
        <span>{formatUsd(row.consensus_median_target_cents)}</span>
      ) : (
        <span className="text-text3">—</span>
      )
    case 'consensus_expected':
      return row.consensus_expected_change_bps != null ? (
        <ChangeBadge bps={row.consensus_expected_change_bps} compact />
      ) : (
        <span className="text-text3">—</span>
      )
    case 'consensus_bullish':
      return row.consensus_bullish_bps != null ? (
        <span className="text-profit">{(row.consensus_bullish_bps / 100).toFixed(0)}%</span>
      ) : (
        <span className="text-text3">—</span>
      )
    case 'consensus_confidence':
      return row.consensus_confidence_bps != null ? (
        <span>{Math.round(row.consensus_confidence_bps / 100)}%</span>
      ) : (
        <span className="text-text3">—</span>
      )
    case 'confidence':
      return <span>{Math.round(row.confidence_bps / 100)}%</span>
    default:
      return null
  }
}

