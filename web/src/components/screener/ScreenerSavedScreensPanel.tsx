import { BellRing, Save, Trash2 } from 'lucide-react'

import type { SavedScreen } from '../../lib/screener'
import { cn } from '../../lib/cn'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { conditionSummary } from './screenerHelpers'

export function ScreenerSavedScreensPanel({
  screens,
  screenName,
  setScreenName,
  alertOnSave,
  setAlertOnSave,
  saveScreen,
  screenMatchCounts,
  screenValidationErrors,
  overwriteScreen,
  loadScreen,
  toggleAlert,
  deleteScreen,
  config,
}: {
  screens: SavedScreen[]
  screenName: string
  setScreenName: (value: string) => void
  alertOnSave: boolean
  setAlertOnSave: (value: boolean) => void
  saveScreen: () => void
  screenMatchCounts: Record<string, number>
  screenValidationErrors: Record<string, string>
  overwriteScreen: (id: string) => void
  loadScreen: (screen: SavedScreen) => void
  toggleAlert: (id: string) => void
  deleteScreen: (screen: SavedScreen) => void
  config: { conditions: unknown[]; columns: unknown[]; logic: string }
}) {
  return (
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
                    className="h-9 w-full rounded-control border border-line bg-bg/70 px-3 text-xs text-text outline-none placeholder:text-text3 focus:border-lavender-dim/50"
                    aria-label="New saved screen name"
                  />
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <label className="flex items-center gap-1.5 text-[11px] text-text2">
                      <input
                        type="checkbox"
                        checked={alertOnSave}
                        onChange={(event) => setAlertOnSave(event.target.checked)}
                        className="size-3.5 accent-lavender"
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
                      const matchedCount = screenMatchCounts[screen.id] ?? 0
                      const validationError = screenValidationErrors[screen.id]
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
                            <Badge
                              tone={validationError ? 'loss' : matchedCount > 0 ? 'lavender-dim' : 'neutral'}
                              mono
                            >
                              {validationError
                                ? 'Invalid'
                                : `${matchedCount} match${matchedCount === 1 ? '' : 'es'}`}
                            </Badge>
                          </div>
                          {validationError && (
                            <p role="alert" className="mt-1 text-[10px] text-loss">
                              {validationError}
                            </p>
                          )}
                          <div className="mt-2 flex flex-wrap items-center gap-1.5">
                            <Button
                              variant="secondary"
                              size="xs"
                              disabled={Boolean(validationError)}
                              onClick={() => loadScreen(screen)}
                            >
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
                                  ? 'border-lavender/40 bg-lavender/12 text-lavender'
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
  )
}
