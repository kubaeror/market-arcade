import { lazy, type ComponentType, type LazyExoticComponent } from 'react'

/** Creates a React.lazy component for a named export. Use the same loader
 * reference when prefetching so Vite/browser module caching dedupes fetches. */
export function lazyNamed<P extends object>(
  loader: () => Promise<Record<string, unknown>>,
  exportName: string,
): LazyExoticComponent<ComponentType<P>> {
  return lazy(async () => {
    const module = await loader()
    return { default: module[exportName] as ComponentType<P> }
  })
}
