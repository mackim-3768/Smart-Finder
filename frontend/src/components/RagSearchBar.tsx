import { useEffect, useRef, useState } from 'react'
import { ExternalLink, FileText, Loader2, Search, Sparkles, X } from 'lucide-react'
import { api, formatBytes, formatDateTime } from '../api'
import type { RagCitation, RagQueryResponse } from '../types'

interface Props {
  profile: string
  currentDir: string
  indexedCount: number
  onJumpToFile: (parentDir: string, filePath: string) => void
  onOpenFile: (filePath: string) => void
  onIndexCurrentDir: () => Promise<void>
  externalQueryTrigger?: { query: string; ts: number } | null
}

const EXAMPLE_PROMPTS = [
  '삼성 보안팀 AWS 점검 내용 요약해줘',
  'ASA AWS 이관 회의록 찾아줘',
  '와이온랩 학교폭력 예방 제안서 요약',
  'Exynos 포털 최신 버전 알려줘',
]

export function RagSearchBar({
  profile,
  currentDir,
  indexedCount,
  onJumpToFile,
  onOpenFile,
  onIndexCurrentDir,
  externalQueryTrigger,
}: Props) {
  const [query, setQuery] = useState('')
  const [open, setOpen] = useState(false)
  const [scopeCurrentOnly, setScopeCurrentOnly] = useState(false)
  const [loading, setLoading] = useState(false)
  const [indexing, setIndexing] = useState(false)
  const [result, setResult] = useState<RagQueryResponse | null>(null)
  const [error, setError] = useState<string | null>(null)

  const inputRef = useRef<HTMLInputElement>(null)
  const containerRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault()
        setOpen(true)
        inputRef.current?.focus()
        inputRef.current?.select()
      } else if (e.key === 'Escape' && open) {
        setOpen(false)
        inputRef.current?.blur()
      }
    }
    window.addEventListener('keydown', onKeyDown)

    const desktopApi = (
      window as unknown as { tidyDesktop?: { onFocusSearch?: (cb: () => void) => () => void } }
    ).tidyDesktop
    const unsub = desktopApi?.onFocusSearch?.(() => {
      setOpen(true)
      inputRef.current?.focus()
      inputRef.current?.select()
    })

    return () => {
      window.removeEventListener('keydown', onKeyDown)
      unsub?.()
    }
  }, [open])

  useEffect(() => {
    const onMouseDown = (e: MouseEvent) => {
      if (containerRef.current && !containerRef.current.contains(e.target as Node)) {
        setOpen(false)
      }
    }
    document.addEventListener('mousedown', onMouseDown)
    return () => document.removeEventListener('mousedown', onMouseDown)
  }, [])

  useEffect(() => {
    if (externalQueryTrigger?.query) {
      setQuery(externalQueryTrigger.query)
      setOpen(true)
      void runRag(externalQueryTrigger.query)
    }
  }, [externalQueryTrigger])

  const runRag = async (qText: string) => {
    const trimmed = qText.trim()
    if (!trimmed) return
    setQuery(trimmed)
    setOpen(true)
    setLoading(true)
    setError(null)
    try {
      const res = await api.ragQuery({
        profile,
        query: trimmed,
        top_k: 6,
        path_prefix: scopeCurrentOnly && currentDir ? currentDir : null,
      })
      setResult(res)
    } catch (e) {
      setError(e instanceof Error ? e.message : 'RAG 검색 오류')
    } finally {
      setLoading(false)
    }
  }

  const handleCitationClick = (c: RagCitation) => {
    onJumpToFile(c.parent_dir, c.path)
    setOpen(false)
  }

  return (
    <div ref={containerRef} className="relative titlebar-no-drag">
      {/* macOS Finder 스타일 깔끔한 상단 검색창 */}
      <form
        onSubmit={(e) => {
          e.preventDefault()
          void runRag(query)
        }}
        className={`flex items-center gap-1.5 rounded-lg border px-2.5 h-7 transition-all ${
          open
            ? 'w-72 sm:w-80 border-[#007aff] bg-white shadow-[0_0_0_3px_rgba(0,122,255,0.18)]'
            : 'w-52 sm:w-64 border-black/10 bg-black/[0.04] hover:bg-black/[0.06]'
        }`}
      >
        {loading ? (
          <Loader2 className="w-3.5 h-3.5 text-[#007aff] animate-spin shrink-0" />
        ) : (
          <Search className="w-3.5 h-3.5 text-[#86868b] shrink-0" />
        )}
        <input
          ref={inputRef}
          value={query}
          onFocus={() => setOpen(true)}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="RAG 검색 (⌘K)"
          aria-label="RAG 검색"
          className="flex-1 bg-transparent text-[12px] text-[#1d1d1f] placeholder:text-[#86868b] focus:outline-none min-w-0"
        />
        {query && (
          <button
            type="button"
            onClick={() => {
              setQuery('')
              setResult(null)
              inputRef.current?.focus()
            }}
            className="text-[#86868b] hover:text-[#1d1d1f]"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        )}
      </form>

      {/* macOS Spotlight 스타일 화이트 RAG 결과 팝오버 */}
      {open && (
        <div className="absolute right-0 top-9 z-50 w-[480px] max-w-[90vw] rounded-2xl border border-black/10 bg-white/95 backdrop-blur-2xl shadow-[0_20px_50px_rgba(0,0,0,0.18)] overflow-hidden">
          <div className="flex items-center justify-between gap-2 border-b border-black/[0.06] bg-[#f5f5f7]/80 px-3.5 py-2 text-[11px]">
            <div className="flex items-center gap-1">
              <button
                type="button"
                onClick={() => setScopeCurrentOnly(false)}
                className={`rounded-md px-2 py-0.5 font-medium transition ${
                  !scopeCurrentOnly
                    ? 'bg-[#007aff] text-white'
                    : 'text-[#6e6e73] hover:bg-black/5'
                }`}
              >
                전체 ({indexedCount})
              </button>
              <button
                type="button"
                disabled={!currentDir}
                onClick={() => setScopeCurrentOnly(true)}
                className={`rounded-md px-2 py-0.5 font-medium transition disabled:opacity-35 ${
                  scopeCurrentOnly
                    ? 'bg-[#007aff] text-white'
                    : 'text-[#6e6e73] hover:bg-black/5'
                }`}
              >
                현재 폴더
              </button>
            </div>
            {currentDir && (
              <button
                type="button"
                disabled={indexing}
                onClick={async () => {
                  setIndexing(true)
                  try {
                    await onIndexCurrentDir()
                    if (query.trim()) await runRag(query)
                  } finally {
                    setIndexing(false)
                  }
                }}
                className="text-[11px] font-medium text-[#007aff] hover:underline disabled:opacity-40"
              >
                {indexing ? '인덱싱 중...' : '현재 폴더 인덱싱'}
              </button>
            )}
          </div>

          <div className="max-h-[65vh] overflow-y-auto p-3.5 space-y-3">
            {!result && !loading && (
              <div className="space-y-2">
                <div className="text-[11px] text-[#86868b]">
                  파일 내용을 자연어로 물어보세요 (Enter)
                </div>
                <div className="flex flex-wrap gap-1.5">
                  {EXAMPLE_PROMPTS.map((p) => (
                    <button
                      key={p}
                      type="button"
                      onClick={() => void runRag(p)}
                      className="rounded-lg border border-black/10 bg-[#f5f5f7] px-2.5 py-1 text-[11px] text-[#1d1d1f] hover:border-[#007aff]/50 hover:bg-[#007aff]/10 hover:text-[#007aff] transition"
                    >
                      {p}
                    </button>
                  ))}
                </div>
              </div>
            )}

            {error && (
              <div className="rounded-xl bg-rose-50 border border-rose-200 px-3 py-2 text-xs text-rose-600">
                {error}
              </div>
            )}

            {loading && (
              <div className="py-8 text-center text-xs text-[#86868b] flex flex-col items-center gap-2">
                <Loader2 className="w-5 h-5 text-[#007aff] animate-spin" />
                <span>로컬 문서 검색 및 RAG 답변 생성 중...</span>
              </div>
            )}

            {result && !loading && (
              <>
                <div className="rounded-xl border border-[#007aff]/20 bg-[#007aff]/[0.05] p-3 space-y-1.5 selectable">
                  <div className="flex items-center justify-between text-[11px]">
                    <span className="inline-flex items-center gap-1 font-semibold text-[#007aff]">
                      <Sparkles className="w-3.5 h-3.5" /> RAG 답변
                    </span>
                    <span className="text-[10px] text-[#86868b]">{result.duration_ms}ms</span>
                  </div>
                  <div className="text-[12px] text-[#1d1d1f] leading-relaxed space-y-1">
                    {result.answer.split('\n').map((line, i) => (
                      <p key={i}>{line.replace(/\*\*/g, '')}</p>
                    ))}
                  </div>
                </div>

                <div className="space-y-1">
                  {result.citations.length === 0 ? (
                    <div className="py-4 text-center text-xs text-[#86868b]">
                      일치하는 문서가 없습니다.
                    </div>
                  ) : (
                    result.citations.map((c) => (
                      <div
                        key={c.file_id}
                        onClick={() => handleCitationClick(c)}
                        className="group rounded-xl px-2.5 py-2 hover:bg-[#007aff]/[0.08] cursor-pointer transition"
                      >
                        <div className="flex items-center justify-between gap-2">
                          <div className="flex items-center gap-2 min-w-0">
                            <span className="shrink-0 w-4 h-4 rounded bg-[#007aff]/15 text-[10px] font-semibold text-[#007aff] flex items-center justify-center">
                              {c.index}
                            </span>
                            <FileText className="w-3.5 h-3.5 text-[#86868b] shrink-0" />
                            <span className="text-[12px] font-medium text-[#1d1d1f] truncate">
                              {c.filename}
                            </span>
                          </div>
                          <div className="flex items-center gap-1.5 shrink-0">
                            <span className="text-[10px] text-[#86868b]">
                              {formatBytes(c.size_bytes)} · {formatDateTime(c.modified_at)}
                            </span>
                            <button
                              type="button"
                              title="파일 열기"
                              onClick={(e) => {
                                e.stopPropagation()
                                onOpenFile(c.path)
                              }}
                              className="rounded p-1 text-[#86868b] hover:bg-black/10 hover:text-[#1d1d1f]"
                            >
                              <ExternalLink className="w-3 h-3" />
                            </button>
                          </div>
                        </div>
                        {c.matched_passages[0] && (
                          <p className="mt-1 pl-6 text-[11px] text-[#6e6e73] line-clamp-2">
                            {c.matched_passages[0]}
                          </p>
                        )}
                      </div>
                    ))
                  )}
                </div>
              </>
            )}
          </div>
        </div>
      )}
    </div>
  )
}
