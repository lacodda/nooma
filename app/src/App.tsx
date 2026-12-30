import { useCallback, useEffect, useRef, useState, useSyncExternalStore, type ClipboardEvent, type KeyboardEvent, type ReactNode } from 'react'
import type { TFunction } from 'i18next'
import { useTranslation } from 'react-i18next'
import { useLocale } from 'dowel-ui'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { open as chooseFolder } from '@tauri-apps/plugin-dialog'
import {
  api,
  type Explained,
  type Found,
  type Health,
  type IndexState,
  type MeaningStatus,
  type Passage,
  type Ranked,
  type Shown,
  type Source,
  type Status,
} from '@/lib/api'
import { splitHighlights } from '@/lib/highlight'
import { utf16Ranges, type Mark } from '@/lib/marks'
import { askOnce, wantsWhy } from '@/lib/why'
import { NoteLine } from '@/Note'
import { flatten, isPassage } from '@/lib/passage'
import { folderOf } from '@/lib/paths'
import { quoteOf, type Source as QuoteSource } from '@/lib/quote'
import { cn } from '@/lib/utils'
import { Preview, type Copying } from '@/Preview'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { HealthPanel, healthCount } from '@/HealthPanel'
import { EmptyState } from '@/components/ui/empty-state'
import { Progress } from '@/components/ui/progress'
import { SearchField } from '@/components/ui/search-field'
import { StatusDot } from '@/components/ui/status-dot'
import { Splitter, SplitterHandle, SplitterPane } from '@/components/ui/splitter'
import { useCommand } from '@/components/ui/commands'
import { ResizeEdges, WindowButtons, useTitleBarGestures } from '@/components/ui/window-frame'

/*
 * The whole window: a bar with the field in it, the results, and a status
 * line. The field lives in the title bar rather than under it - the search is
 * the product, and a strip above it that only holds the window's buttons
 * would be the system title bar the line removed, drawn again by hand.
 *
 * There is no splash. The window is spotlight-shaped - summoned, typed into,
 * dismissed - and anything between opening it and typing is in the way. The
 * index is kept up to date in the background - by the window's own thread,
 * which watches the folders - while the field already answers from what is
 * stored; the page only hears how it goes.
 *
 * Results are one list, ranked from both halves: the documents that hold the
 * words and the documents close in meaning, each once. Where the window is
 * wide enough, the row selected is read beside the list, in its document
 * (see `Preview.tsx`); where it is not, the list has the window, and Enter
 * still opens the row at the place it was found. The words answer in
 * milliseconds; the whole answer waits for the model to read the query - tens
 * of milliseconds, or a batch of the background reading when that is running.
 * The words' answer is held back a moment, so that a whole answer arriving
 * soon is drawn alone rather than reordering the list under the eye, and
 * stands in when it does not.
 */

/** Computing vectors in the background. `started` and `from` date the run,
 * so the time left can be told from its pace. */
type Vectors =
  | { kind: 'idle' }
  | { kind: 'running'; done: number; total: number; started: number; from: number }
  /** Waiting for the power: the machine runs on its battery. */
  | { kind: 'held' }
  | { kind: 'busy' }
  | { kind: 'failed'; message: string }

type Fetching = { kind: 'idle' } | { kind: 'running'; done: number; total: number } | { kind: 'failed'; message: string }

const inTauri = () => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

/** How long typing has to pause before the query is sent. Short: the exact
 * index answers in milliseconds, and a slower field feels like a slower one. */
const DEBOUNCE_MS = 60

/** The time left is not told before a run has this long a pace behind it. */
const PACE_MS = 20_000

/** How long the words' answer waits for the whole one before it is shown. */
const GRACE_MS = 120

/** The width from which the list and the preview stand side by side: below
 * it a row's fragment is the preview there is room for. */
const WIDE = '(min-width: 860px)'

/** Where the window keeps how the list and the preview share it. */
const SIZES_KEY = 'nooma.preview.sizes'

/** How long a quote taken says so on its button. */
const COPIED_MS = 1600

function subscribeTo(query: string) {
  return (changed: () => void) => {
    const list = typeof window.matchMedia === 'function' ? window.matchMedia(query) : null
    list?.addEventListener('change', changed)
    return () => list?.removeEventListener('change', changed)
  }
}

/** Whether the window matches a media query, as it is resized. */
function useMedia(query: string): boolean {
  return useSyncExternalStore(subscribeTo(query), () => typeof window.matchMedia === 'function' && window.matchMedia(query).matches)
}

function savedSizes(): number[] | undefined {
  try {
    const sizes: unknown = JSON.parse(localStorage.getItem(SIZES_KEY) ?? 'null')
    return Array.isArray(sizes) && sizes.length === 2 && sizes.every((size) => typeof size === 'number') ? (sizes as number[]) : undefined
  } catch {
    return undefined
  }
}

function saveSizes(sizes: number[]) {
  try {
    localStorage.setItem(SIZES_KEY, JSON.stringify(sizes))
  } catch {
    // A window that cannot keep its layout opens at the usual one.
  }
}

/** The text selected inside the preview, when there is some. */
function selectedInPreview(): string | null {
  const selection = typeof window.getSelection === 'function' ? window.getSelection() : null
  const text = selection?.toString().trim() ?? ''
  const node = selection?.anchorNode ?? null
  const element = node instanceof Element ? node : (node?.parentElement ?? null)
  return text !== '' && element?.closest('[data-preview]') !== null && element !== null ? text : null
}

export function App() {
  const { t } = useTranslation()
  const [status, setStatus] = useState<Status | null>(null)
  const [indexState, setIndexState] = useState<IndexState | null>(null)
  /** Why the page could not even ask how the index is, if it could not. */
  const [unreachable, setUnreachable] = useState<string | null>(null)
  const [health, setHealth] = useState<Health | null>(null)
  const [healthOpen, setHealthOpen] = useState(false)
  const [query, setQuery] = useState('')
  /** The pasted passage being searched for, when the field holds one. */
  const [example, setExample] = useState<string | null>(null)
  /** The answer the list shows: the words' alone, or the whole one. */
  const [found, setFound] = useState<Found | null>(null)
  /** The whole answer is still coming. */
  const [pending, setPending] = useState(false)
  const [failure, setFailure] = useState<string | null>(null)
  const [meaningFailure, setMeaningFailure] = useState<string | null>(null)
  const [meaningStatus, setMeaningStatus] = useState<MeaningStatus | null>(null)
  const [vectors, setVectors] = useState<Vectors>({ kind: 'idle' })
  const [fetching, setFetching] = useState<Fetching>({ kind: 'idle' })
  /** Bumped when the vectors change, so the shown results follow them. */
  const [vectorsVersion, setVectorsVersion] = useState(0)
  const [selected, setSelected] = useState(0)
  /** The document selected, so the selection stays on it when the whole
   * answer replaces the words'. */
  const selectedPath = useRef<string | null>(null)
  const asked = useRef(0)
  const wide = useMedia(WIDE)
  /** What the preview showed last, and for which row: what a quote takes. */
  const shown = useRef<{ path: string; line: number; shown: Shown | null } | null>(null)
  const [copying, setCopying] = useState<Copying>('idle')
  const copied = useRef<ReturnType<typeof setTimeout>>(undefined)
  useEffect(() => () => clearTimeout(copied.current), [])

  const select = useCallback((index: number, hits: readonly Ranked[]) => {
    setSelected(index)
    selectedPath.current = hits[index]?.path ?? null
  }, [])

  /** Why a row of the answer shown was found, asked once per search: the
   * list and the preview ask through it alike. */
  const why = useRef<(hit: Ranked) => Promise<Explained | null>>(() => Promise.resolve(null))
  const explainRow = useCallback((hit: Ranked) => why.current(hit), [])

  /** Ask each row the meaning found with nothing marked why, top first, and
   * show the sentence that answered as it comes. Stops when another search
   * starts; a row that cannot be told keeps its chunk's opening. */
  const tellWhy = useCallback((answer: Found, text: string, passage: boolean, current: () => boolean) => {
    why.current = askOnce(async (path, line) => {
      const told = await api.explain(text, passage, path, line)
      if (current() && told !== null && told !== undefined) {
        const { fragment, closest } = told
        setFound((shown) =>
          shown === null
            ? shown
            : { ...shown, hits: shown.hits.map((row) => (row.path === path && row.line === line ? { ...row, fragment, closest } : row)) },
        )
      }
      return told ?? null
    })
    const ask = why.current
    void (async () => {
      for (const hit of answer.hits) {
        if (!current()) return
        if (!wantsWhy(hit)) continue
        try {
          await ask(hit)
        } catch {
          // The model failed on a sentence it read for a search a moment
          // ago: the rows stay as the search showed them, which is still
          // the answer.
          return
        }
      }
    })()
  }, [])

  const runSearch = useCallback(
    (text: string, passage: string | null) => {
      const ticket = ++asked.current
      // An older query answering after a newer one must not overwrite it.
      const current = () => ticket === asked.current
      if (passage === null && text.trim() === '') {
        setFound(null)
        setPending(false)
        setFailure(null)
        setMeaningFailure(null)
        return
      }
      let shownOnce = false
      const show = (next: Found) => {
        setFound(next)
        setFailure(null)
        // A new query starts at the top; the whole answer to the same query
        // keeps the document that was selected, wherever it moved.
        const kept = shownOnce ? next.hits.findIndex((hit) => hit.path === selectedPath.current) : -1
        select(Math.max(kept, 0), next.hits)
        shownOnce = true
      }
      let whole: 'coming' | 'none' | 'shown' = 'coming'
      let words: Found | null = null
      const started = Date.now()
      setPending(true)
      if (passage !== null) {
        // A paragraph's words are not a query: every one of them would have
        // to occur, and the words would answer with noise.
        setFound(null)
        setFailure(null)
      }
      const both = passage === null ? api.searchHybrid(text) : api.similar(passage)
      both
        .then((result) => {
          if (!current()) return
          setPending(false)
          setMeaningFailure(null)
          if (result !== null) {
            whole = 'shown'
            show(result)
            tellWhy(result, passage ?? text, passage !== null, current)
          } else {
            whole = 'none'
            if (words !== null) show(words)
          }
        })
        .catch((error: unknown) => {
          if (!current()) return
          whole = 'none'
          setPending(false)
          setMeaningFailure(String(error))
          if (words !== null) show(words)
        })
      if (passage !== null) return
      api
        .search(text)
        .then((result) => {
          if (!current() || whole === 'shown') return
          words = result
          if (whole === 'none') {
            show(result)
            return
          }
          const wait = Math.max(0, GRACE_MS - (Date.now() - started))
          setTimeout(() => {
            if (current() && whole === 'coming') show(result)
          }, wait)
        })
        .catch((error: unknown) => {
          if (current()) setFailure(String(error))
        })
    },
    [select, tellWhy],
  )

  const readMeaningStatus = useCallback(async () => {
    const current = await api.meaningStatus()
    setMeaningStatus(current ?? null)
    return current ?? null
  }, [])

  /** Catch the vectors up with the index, in the background, once there is
   * a model to compute them with: the window's thread does it after every
   * update, and the page once the model has arrived. */
  const computeVectors = useCallback(async () => {
    const current = await readMeaningStatus()
    if (current?.present) await api.updateVectors()
  }, [readMeaningStatus])

  /** Of the state the page was sent and the one it asked for, the newer. */
  const followIndex = useCallback((next: IndexState) => {
    setIndexState((shown) => (shown !== null && shown.seq > next.seq ? shown : next))
  }, [])

  // The background work reports as it goes, for as long as the window is
  // open: the index kept up to date, the vectors being computed, and the
  // model being fetched.
  useEffect(() => {
    if (!inTauri()) return
    const stops = [
      api.onIndexState(followIndex),
      api.onVectorsHeld(() => setVectors({ kind: 'held' })),
      api.onVectorsProgress(({ done, total }) =>
        setVectors((previous) =>
          previous.kind === 'running' && previous.total === total
            ? { ...previous, done }
            : { kind: 'running', done, total, started: Date.now(), from: done },
        ),
      ),
      api.onVectorsDone(({ error }) => {
        setVectors(error === null ? { kind: 'idle' } : error === 'busy' ? { kind: 'busy' } : { kind: 'failed', message: error })
        setVectorsVersion((version) => version + 1)
        void readMeaningStatus()
      }),
      api.onModelProgress(({ done, total }) => setFetching({ kind: 'running', done, total })),
      api.onModelDone((error) => {
        setFetching(error === null ? { kind: 'idle' } : { kind: 'failed', message: error })
        if (error === null) void computeVectors()
        else void readMeaningStatus()
      }),
    ]
    return () => {
      for (const stop of stops) void stop.then((unlisten) => unlisten())
    }
  }, [computeVectors, readMeaningStatus, followIndex])

  // Open: show the window once there is something in it, and ask how the
  // index is - the window's thread is already catching it up.
  useEffect(() => {
    if (inTauri()) void getCurrentWindow().show()
    api
      .indexState()
      .then(followIndex)
      .catch((error: unknown) => setUnreachable(String(error)))
  }, [followIndex])

  // Every finished update may have changed what the library holds and what
  // it lacks: read both again, and what the meaning has caught up with.
  const passes = indexState?.passes ?? 0
  useEffect(() => {
    api
      .status()
      .then(setStatus)
      .catch((error: unknown) => setUnreachable(String(error)))
    api
      .health()
      .then((current) => setHealth(current ?? null))
      .catch(() => setHealth(null))
    api
      .meaningStatus()
      .then((current) => setMeaningStatus(current ?? null))
      .catch(() => undefined)
  }, [passes])

  // Results follow the query, and follow the index and the vectors as they
  // fill.
  useEffect(() => {
    const timer = setTimeout(() => runSearch(query, example), DEBOUNCE_MS)
    return () => clearTimeout(timer)
  }, [query, example, status, vectorsVersion, runSearch])

  const addFolder = useCallback(async () => {
    const folder = await chooseFolder({ directory: true, title: t('sources.choose') })
    if (typeof folder !== 'string') return
    try {
      setStatus(await api.addSource(folder))
    } catch (error) {
      setUnreachable(String(error))
    }
  }, [t])

  const fetchModel = useCallback(async () => {
    setFetching({ kind: 'running', done: 0, total: meaningStatus?.bytes ?? 0 })
    try {
      await api.fetchModel()
    } catch (error) {
      setFetching({ kind: 'failed', message: String(error) })
    }
  }, [meaningStatus])

  const onQuery = useCallback((value: string) => {
    setExample(null)
    setQuery(value)
  }, [])

  const onPaste = (event: ClipboardEvent<HTMLInputElement>) => {
    const pasted = event.clipboardData.getData('text')
    if (!isPassage(pasted)) return
    event.preventDefault()
    setExample(pasted)
    setQuery(flatten(pasted))
  }

  const rows = found?.hits ?? []
  const row = rows[selected]

  const onShown = useCallback((path: string, line: number, next: Shown | null) => {
    shown.current = { path, line, shown: next }
  }, [])

  /** Take the row selected away as a quote: what is selected in the preview,
   * or the whole chunk found, with the file and the place under it. */
  const quote = useCallback(async () => {
    if (row === undefined) return
    const told = (state: Copying) => {
      setCopying(state)
      clearTimeout(copied.current)
      copied.current = setTimeout(() => setCopying('idle'), COPIED_MS)
    }
    try {
      const kept = shown.current
      const preview =
        kept !== null && kept.path === row.path && kept.line === row.line && kept.shown !== null ? kept.shown : await api.preview(row.path, row.line, null, 0, 0)
      const passage = preview?.passages[preview.found]
      if (preview === null || passage === undefined) {
        told('failed')
        return
      }
      await navigator.clipboard.writeText(quoteOf(selectedInPreview() ?? passage.text, sourceOf(preview, passage, t)))
      told('copied')
    } catch {
      told('failed')
    }
  }, [row, t])

  useCommand({
    id: 'quote',
    label: t('preview.quote'),
    keys: 'Mod+Shift+C',
    whileTyping: true,
    enabled: row !== undefined,
    run: () => void quote(),
  })

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'ArrowDown') {
      event.preventDefault()
      select(Math.min(selected + 1, Math.max(rows.length - 1, 0)), rows)
    } else if (event.key === 'ArrowUp') {
      event.preventDefault()
      select(Math.max(selected - 1, 0), rows)
    } else if (event.key === 'Enter') {
      if (!row) return
      event.preventDefault()
      void (event.ctrlKey || event.metaKey ? api.reveal(row.path) : api.open(row.path, row.line))
    }
  }

  const body = (
    <Body
      status={status}
      query={query}
      example={example}
      found={found}
      pending={pending}
      failure={failure}
      meaningFailure={meaningFailure}
      meaningStatus={meaningStatus}
      vectors={vectors}
      fetching={fetching}
      selected={selected}
      onSelect={(index) => select(index, rows)}
      onAddFolder={addFolder}
      onFetchModel={fetchModel}
    />
  )

  return (
    <div className="flex h-full flex-col bg-bg text-text">
      <ResizeEdges />
      <Titlebar query={query} onQuery={onQuery} onKeyDown={onKeyDown} onPaste={onPaste} />
      <main className="min-h-0 flex-1">
        {wide && row !== undefined ? (
          <Splitter defaultSizes={savedSizes() ?? [56, 44]} onSizesChange={saveSizes}>
            <SplitterPane min={35} className="overflow-y-auto">
              {body}
            </SplitterPane>
            <SplitterHandle label={t('preview.resize')} />
            <SplitterPane min={28}>
              <Preview
                hit={row}
                query={example === null ? query : null}
                explain={explainRow}
                stamp={passes}
                onShown={onShown}
                onQuote={() => void quote()}
                copying={copying}
                sources={status?.sources ?? []}
              />
            </SplitterPane>
          </Splitter>
        ) : (
          <div className="h-full overflow-y-auto">{body}</div>
        )}
      </main>
      {/* The quote taken by its key, said where the preview's button is not. */}
      <span role="status" aria-live="polite" className="sr-only">
        {copying === 'copied' ? t('preview.copied') : copying === 'failed' ? t('preview.copyFailed') : ''}
      </span>
      <StatusBar
        status={status}
        indexState={indexState}
        unreachable={unreachable}
        health={health}
        found={found}
        meaningStatus={meaningStatus}
        vectors={vectors}
        fetching={fetching}
        onAddFolder={addFolder}
        onHealth={() => setHealthOpen(true)}
      />
      {health !== null && status !== null && (
        <HealthPanel health={health} sources={status.sources} open={healthOpen} onOpenChange={setHealthOpen} />
      )}
    </div>
  )
}

function Titlebar({
  query,
  onQuery,
  onKeyDown,
  onPaste,
}: {
  query: string
  onQuery: (value: string) => void
  onKeyDown: (event: KeyboardEvent<HTMLInputElement>) => void
  onPaste: (event: ClipboardEvent<HTMLInputElement>) => void
}) {
  const { t } = useTranslation()
  const gestures = useTitleBarGestures()
  return (
    <header className="flex h-titlebar shrink-0 items-center gap-3 border-b border-line bg-raise pl-3" {...gestures}>
      <Mark />
      <SearchField
        value={query}
        onValueChange={onQuery}
        onKeyDown={onKeyDown}
        onPaste={onPaste}
        aria-label={t('search.label')}
        placeholder={t('search.placeholder')}
        clearLabel={t('search.clear')}
        shortcut={{ id: 'search', label: t('search.label'), keys: 'Mod+K' }}
        autoFocus
        spellCheck={false}
        className="w-full max-w-2xl"
      />
      <WindowButtons
        className="ml-auto"
        labels={{
          minimize: t('window.minimize'),
          maximize: t('window.maximize'),
          restore: t('window.restore'),
          close: t('window.close'),
        }}
      />
    </header>
  )
}

/** The product's mark, small: the hexagon and its code, in the accent. */
function Mark() {
  return (
    <svg viewBox="0 0 100 100" className="size-5 shrink-0 text-accent" aria-hidden>
      <polygon
        points="50,5 89,27.5 89,72.5 50,95 11,72.5 11,27.5"
        fill="currentColor"
        stroke="currentColor"
        strokeWidth="9"
        strokeLinejoin="round"
      />
      <text
        x="50"
        y="66"
        textAnchor="middle"
        className="fill-on-accent font-mono"
        fontWeight="800"
        fontSize="46"
      >
        nm
      </text>
    </svg>
  )
}

/** Megabytes for a person, as the CLI says them. */
function megabytes(bytes: number): string {
  return String(Math.round(bytes / 1_000_000))
}

function Body({
  status,
  query,
  example,
  found,
  pending,
  failure,
  meaningFailure,
  meaningStatus,
  vectors,
  fetching,
  selected,
  onSelect,
  onAddFolder,
  onFetchModel,
}: {
  status: Status | null
  query: string
  example: string | null
  found: Found | null
  pending: boolean
  failure: string | null
  meaningFailure: string | null
  meaningStatus: MeaningStatus | null
  vectors: Vectors
  fetching: Fetching
  selected: number
  onSelect: (index: number) => void
  onAddFolder: () => void
  onFetchModel: () => void
}) {
  const { t } = useTranslation()
  if (status === null) return null
  if (status.sources.length === 0) {
    return (
      <EmptyState
        className="h-full"
        title={t('sources.none')}
        body={t('sources.noneBody')}
        action={
          <Button variant="primary" onClick={onAddFolder}>
            {t('sources.add')}
          </Button>
        }
      />
    )
  }
  if (failure !== null) {
    return <EmptyState className="h-full" variant="error" title={t('results.failed')} body={failure} />
  }
  if (example === null && query.trim() === '') {
    return <EmptyState className="h-full" title={t('results.type')} body={t('results.typeBody')} />
  }
  // The words' answer is held back a moment for the whole one: nothing to
  // draw yet, and an empty frame for a few milliseconds reads as nothing.
  if (example === null && found === null) return null

  const hits = found?.hits ?? []
  const byMeaning = found?.by_meaning ?? false
  // Nothing from either half: the whole window says so, with what to try.
  if (example === null && byMeaning && hits.length === 0) {
    return <EmptyState className="h-full" variant="filtered" title={t('results.nothing')} body={t('results.nothingBody')} />
  }
  // What the half by meaning could not do, once it is known that it could
  // not: an offer of the model above the list, or what is still missing.
  const notice =
    !byMeaning && !pending ? (
      <MeaningNotice
        failure={meaningFailure}
        meaningStatus={meaningStatus}
        vectors={vectors}
        fetching={fetching}
        actionOnly={hits.length > 0}
        onFetchModel={onFetchModel}
      />
    ) : null
  const notes = [
    ...(found !== null && !found.all_words && hits.some((hit) => hit.words !== null) ? [t('results.partial')] : []),
    // No row holds a word of the query: what the meaning gives is the nearest
    // there is, which in a small library is all of it, and a query of nonsense
    // has a nearest too. Said, not hidden - see ADR 0015. What is `like:` a
    // document holds every word asked for beside it, though no word found it.
    ...(example === null && byMeaning && found?.all_words === false && hits.length > 0 && hits.every((hit) => hit.words === null)
      ? [t('results.onlyMeaning')]
      : []),
    ...(found !== null && found.behind > 0 ? [t('results.behind', { count: found.behind })] : []),
  ]
  const best = hits[0]?.score ?? 1
  return (
    <div className="py-1.5">
      {notice}
      <SectionHeading
        title={example !== null ? t('results.similarSection') : t('results.found', { count: hits.length })}
        note={notes.length > 0 ? notes.join(' · ') : undefined}
      />
      {found !== null && hits.length === 0 && <Quiet>{example !== null ? t('results.nothingSimilar') : t('results.nothingWords')}</Quiet>}
      <ul aria-label={t('results.label')} className="pb-1.5">
        {hits.map((hit, index) => (
          <ResultRow
            key={hit.path}
            hit={hit}
            allWords={found?.all_words ?? true}
            sources={status.sources}
            relevance={best > 0 ? hit.score / best : 0}
            selected={index === selected}
            onSelect={() => onSelect(index)}
          />
        ))}
      </ul>
    </div>
  )
}

function SectionHeading({ title, note }: { title: string; note?: string }) {
  return (
    <h2 className="flex items-baseline gap-2 px-4 pt-2.5 pb-1 font-mono text-2xs tracking-wider text-faint uppercase">
      <span>{title}</span>
      {note !== undefined && <span className="tracking-normal normal-case">· {note}</span>}
    </h2>
  )
}

function Quiet({ children }: { children: ReactNode }) {
  return <p className="px-4 pb-2.5 text-xs text-dim">{children}</p>
}

/** What the half by meaning says when it did not answer: why, and what would
 * change that. Above a list, only what asks for an action - the model to
 * fetch, a failure - is said: the status line tells the rest. */
function MeaningNotice({
  failure,
  meaningStatus,
  vectors,
  fetching,
  actionOnly,
  onFetchModel,
}: {
  failure: string | null
  meaningStatus: MeaningStatus | null
  vectors: Vectors
  fetching: Fetching
  actionOnly: boolean
  onFetchModel: () => void
}) {
  const { t, i18n } = useTranslation()
  const locale = useLocale(i18n.language)
  if (meaningStatus === null) return null
  if (failure !== null) return <Quiet>{t('meaning.failed', { message: failure })}</Quiet>

  const box = (children: ReactNode) => <div className="mx-4 mb-2.5 rounded-md border border-line bg-raise p-3">{children}</div>

  if (!meaningStatus.present) {
    if (fetching.kind === 'running') {
      return box(
        <Progress label={t('meaning.downloading')} value={fetching.total > 0 ? fetching.done : null} max={Math.max(fetching.total, 1)} size="sm">
          {t('meaning.downloadingOf', { done: megabytes(fetching.done), total: megabytes(fetching.total) })}
        </Progress>,
      )
    }
    return box(
      <div className="flex flex-col gap-2">
        <p className="text-sm font-semibold">{t('meaning.needsModel')}</p>
        <p className="text-xs leading-relaxed text-dim">{t('meaning.needsModelBody', { size: megabytes(meaningStatus.bytes) })}</p>
        {fetching.kind === 'failed' && <p className="text-xs text-bad">{t('meaning.downloadFailed', { message: fetching.message })}</p>}
        <div>
          <Button variant="primary" size="sm" onClick={onFetchModel}>
            {fetching.kind === 'failed' ? t('meaning.retry') : t('meaning.download')}
          </Button>
        </div>
      </div>,
    )
  }
  if (actionOnly) return null
  if (vectors.kind === 'running') {
    return box(
      <Progress label={t('meaning.reading')} value={vectors.total > 0 ? vectors.done : null} max={Math.max(vectors.total, 1)} size="sm">
        {t('meaning.readingOf', { done: vectors.done.toLocaleString(locale), total: vectors.total.toLocaleString(locale) })}
      </Progress>,
    )
  }
  return <Quiet>{t('meaning.notYet')}</Quiet>
}

/** The badge before a row's title: what kind of file it is, as its bytes
 * say it - a PDF saved with no extension is a PDF. */
const KIND_LABELS: Record<Ranked['kind'], string> = { markdown: 'MD', text: 'TXT', pdf: 'PDF', docx: 'DOCX', epub: 'EPUB', image: 'IMG' }

/** Where in its file a hit is, said for a person: the line a note opens at,
 * the page of a PDF. A Word document, a book or a picture is found in by its
 * headings, which the row says already. */
function placeOf(hit: Ranked, t: TFunction): string | null {
  if (hit.page !== undefined) return t('results.page', { page: hit.page })
  if (hit.kind === 'markdown' || hit.kind === 'text') return t('results.line', { line: hit.line })
  return null
}

function ResultRow({
  hit,
  allWords,
  sources,
  relevance,
  selected,
  onSelect,
}: {
  hit: Ranked
  allWords: boolean
  sources: readonly Source[]
  relevance: number
  selected: boolean
  onSelect: () => void
}) {
  const { t } = useTranslation()
  const element = useRef<HTMLLIElement>(null)
  useEffect(() => {
    if (selected) element.current?.scrollIntoView?.({ block: 'nearest' })
  }, [selected])

  // A note's top heading is usually its title; saying it twice is noise.
  const headings = hit.headings[0] === hit.title ? hit.headings.slice(1) : hit.headings
  const place = placeOf(hit, t)
  const where = [folderOf(hit.path, sources), ...(headings.length > 0 ? [headings.join(' › ')] : []), ...(place === null ? [] : [place])]
  const badge = 'shrink-0 rounded-xs px-1.5 py-0 font-mono text-2xs font-normal'
  return (
    <li
      ref={element}
      aria-selected={selected}
      onClick={onSelect}
      onDoubleClick={() => void api.open(hit.path, hit.line)}
      className={cn(
        'cursor-default border-l-2 px-4 py-2.5',
        selected ? 'border-accent bg-accent-soft' : 'border-transparent hover:bg-soft',
      )}
    >
      <div className="flex min-w-0 items-center gap-2">
        <span className="shrink-0 rounded-xs border border-line px-1 font-mono text-2xs font-semibold text-dim">
          {KIND_LABELS[hit.kind]}
        </span>
        <span className="truncate text-sm font-semibold">{hit.title}</span>
        {/* Which halves found it. The cosine is in the meaning's hint: it
          * means the same from one search to the next, the bar does not. */}
        {hit.words !== null && (
          <Badge variant="info" title={allWords ? t('results.wordsHint') : t('results.someWordsHint')} className={badge}>
            {allWords ? t('results.words') : t('results.someWords')}
          </Badge>
        )}
        {hit.meaning !== null && (
          <Badge variant="accent" title={t('results.meaningHint', { score: hit.meaning.score.toFixed(2) })} className={badge}>
            {t('results.meaning')}
          </Badge>
        )}
        {hit.across && (
          <Badge variant="outline" title={t('results.acrossHint')} className={badge}>
            {t('results.across')}
          </Badge>
        )}
        {/* Text read out of a picture: its words may be misread. */}
        {hit.recognized === true && (
          <Badge variant="outline" title={t('results.ocrHint')} className={badge}>
            {t('results.ocr')}
          </Badge>
        )}
        {/* Copies of this text, folded into the row: their places are in the
          * hint, and in the preview. */}
        {hit.copies.length > 0 && (
          <Badge
            variant="outline"
            title={[t('results.copiesHint', { count: hit.copies.length + 1 }), hit.path, ...hit.copies.map((copy) => copy.path)].join('\n')}
            className={badge}
          >
            {t('results.copies', { count: hit.copies.length + 1 })}
          </Badge>
        )}
        <span className="ml-auto flex shrink-0 items-center" aria-hidden>
          <span className="h-0.5 w-11 overflow-hidden rounded-full bg-line">
            <span className="block h-full rounded-full bg-accent" style={{ width: `${Math.round(relevance * 100)}%` }} />
          </span>
        </span>
      </div>
      <div className="mt-0.5 truncate font-mono text-2xs text-faint" title={hit.path}>
        {where.join(' · ')}
      </div>
      {hit.fragment !== '' && (
        <p className="mt-1 line-clamp-2 text-xs leading-relaxed text-dim">
          {/* The words matched are marked as the words' badge is coloured;
            * the sentence that answered by meaning, as the meaning's. A note
            * reads as the note does, not as its markdown is typed. */}
          {hit.kind === 'markdown' ? (
            <NoteLine text={hit.fragment} marks={marksOf(hit)} />
          ) : (
            splitHighlights(hit.fragment, hit.closest !== undefined ? [hit.closest] : hit.highlights).map((piece, index) =>
              piece.marked ? (
                <mark
                  key={index}
                  className={cn('px-px text-text', hit.closest !== undefined ? 'rounded-xs bg-accent-soft' : 'border-b border-info bg-info-soft')}
                >
                  {piece.text}
                </mark>
              ) : (
                <span key={index}>{piece.text}</span>
              ),
            )
          )}
        </p>
      )}
    </li>
  )
}

/** The marks on a row's fragment, as the note's renderer counts them: the
 * sentence that answered, or else the words matched. */
function marksOf(hit: Ranked): Mark[] {
  if (hit.closest !== undefined) {
    return utf16Ranges(hit.fragment, [hit.closest]).map(([start, end]) => ({ start, end, kind: 'closest' }))
  }
  return utf16Ranges(hit.fragment, hit.highlights).map(([start, end]) => ({ start, end, kind: 'word' }))
}

/** Where a quote of a passage says it is from: the line of a file opened in
 * an editor, the page of a PDF, the headings of anything else. */
function sourceOf(preview: Shown, passage: Passage, t: TFunction): QuoteSource {
  if (preview.kind === 'markdown' || preview.kind === 'text') return { path: preview.path, line: passage.line }
  if (passage.page !== undefined) return { path: preview.path, page: t('results.page', { page: passage.page }) }
  const headings = passage.headings[0] === preview.title ? passage.headings.slice(1) : passage.headings
  return { path: preview.path, headings }
}

/** What the status line says about the meaning half, and in which tone. */
function meaningState(
  meaningStatus: MeaningStatus | null,
  vectors: Vectors,
  fetching: Fetching,
  t: TFunction,
  locale: string,
): { tone: 'good' | 'warn' | 'bad' | 'info' | 'neutral'; label: string; title?: string } | null {
  if (meaningStatus === null) return null
  if (fetching.kind === 'running') {
    const percent = fetching.total > 0 ? Math.floor((fetching.done / fetching.total) * 100) : 0
    return { tone: 'info', label: t('status.meaningFetching', { percent }) }
  }
  if (!meaningStatus.present) return { tone: 'neutral', label: t('status.meaningNoModel') }
  if (vectors.kind === 'running') {
    const label = t('status.meaningReading', { done: vectors.done.toLocaleString(locale), total: vectors.total.toLocaleString(locale) })
    const elapsed = Date.now() - vectors.started
    const read = vectors.done - vectors.from
    if (elapsed < PACE_MS || read <= 0) return { tone: 'warn', label }
    const minutes = Math.max(1, Math.ceil(((elapsed / read) * (vectors.total - vectors.done)) / 60_000))
    return { tone: 'warn', label: `${label} · ${t('status.meaningLeft', { minutes })}` }
  }
  if (vectors.kind === 'held') return { tone: 'info', label: t('status.meaningHeld'), title: t('status.heldHint') }
  if (vectors.kind === 'busy') return { tone: 'info', label: t('status.meaningBusy') }
  if (vectors.kind === 'failed') return { tone: 'bad', label: t('status.meaningFailed'), title: vectors.message }
  if (meaningStatus.passages === null) return { tone: 'neutral', label: t('status.meaningNone') }
  if (meaningStatus.behind > 0) return { tone: 'warn', label: t('status.meaningBehind', { count: meaningStatus.behind }) }
  return { tone: 'good', label: t('status.meaningReady') }
}

/** What the status line says about the index, in which tone, and the
 * longer word for its tooltip. */
function indexStateOf(
  status: Status,
  indexState: IndexState | null,
  unreachable: string | null,
  t: TFunction,
): { tone: 'good' | 'warn' | 'bad' | 'info'; label: string; title?: string } {
  if (unreachable !== null) return { tone: 'bad', label: t('status.failed'), title: unreachable }
  switch (indexState?.kind) {
    case 'running':
      return {
        tone: 'warn',
        label: indexState.total > 0 ? t('status.indexing', { done: indexState.done, total: indexState.total }) : t('status.starting'),
      }
    case 'held':
      return { tone: 'info', label: t('status.held'), title: t('status.heldHint') }
    case 'busy':
      return { tone: 'info', label: t('status.busy') }
    case 'failed':
      return { tone: 'bad', label: t('status.failed'), title: indexState.message }
    default:
      if (status.stale !== null) return { tone: 'warn', label: t('status.stale') }
      return {
        tone: 'good',
        label: t('status.current'),
        title: indexState?.watching === true ? t('status.watchingHint') : t('status.unwatchedHint'),
      }
  }
}

function StatusBar({
  status,
  indexState,
  unreachable,
  health,
  found,
  meaningStatus,
  vectors,
  fetching,
  onAddFolder,
  onHealth,
}: {
  status: Status | null
  indexState: IndexState | null
  unreachable: string | null
  health: Health | null
  found: Found | null
  meaningStatus: MeaningStatus | null
  vectors: Vectors
  fetching: Fetching
  onAddFolder: () => void
  onHealth: () => void
}) {
  const { t, i18n } = useTranslation()
  const locale = useLocale(i18n.language)
  if (status === null) return <footer className="h-7 shrink-0 border-t border-line bg-raise" />

  const state = indexStateOf(status, indexState, unreachable, t)
  const half = status.sources.length > 0 ? meaningState(meaningStatus, vectors, fetching, t, locale) : null
  const lacking = health === null ? 0 : healthCount(health)

  return (
    <footer className="flex h-7 shrink-0 items-center gap-4 border-t border-line bg-raise px-4 font-mono text-2xs whitespace-nowrap text-faint">
      {status.sources.length > 0 && (
        <span className="shrink-0" title={state.title}>
          <StatusDot status={state.tone} label={state.label} showLabel />
        </span>
      )}
      {half !== null && (
        <span className="shrink-0" title={half.title}>
          <StatusDot status={half.tone} label={half.label} showLabel />
        </span>
      )}
      {/* What the index lacks, when it lacks anything: the way to the panel
        * that says what and why. */}
      {status.sources.length > 0 && lacking > 0 && (
        <Button variant="icon" size="sm" className="h-5 shrink-0 px-1.5 font-mono text-2xs" onClick={onHealth}>
          <StatusDot status="warn" label={t('health.chip', { count: lacking })} showLabel />
        </Button>
      )}
      {/* The counts give way first when the window is narrow: the states
        * beside them are what the line is for. */}
      {status.sources.length > 0 && (
        <span className="min-w-0 truncate">
          {t('status.documents', { count: status.documents })} · {t('status.sources', { count: status.sources.length })}
        </span>
      )}
      {status.sources.length > 0 && (
        <Button variant="icon" size="sm" className="h-5 shrink-0 px-1.5 font-mono text-2xs" onClick={onAddFolder}>
          + {t('sources.addShort')}
        </Button>
      )}
      {/* Then the time an answer took: in a window at its narrowest, the
        * states and the way to what the index lacks need the room. */}
      <span className="ml-auto shrink-0 max-sm:hidden">
        {found !== null ? t('status.took', { ms: found.took_ms }) : t('status.offline')}
      </span>
    </footer>
  )
}
