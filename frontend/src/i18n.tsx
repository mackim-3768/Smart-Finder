import { createContext, useContext, useEffect, useState, type ReactNode } from 'react'
import type { AppLanguage } from './types'

const STORAGE_KEY = 'smart_finder_lang'

export function loadStoredLanguage(): AppLanguage {
  try {
    const v = window.localStorage.getItem(STORAGE_KEY)
    if (v === 'ko' || v === 'en') return v
  } catch {
    // ignore
  }
  return 'en'
}

export function saveStoredLanguage(lang: AppLanguage) {
  try {
    window.localStorage.setItem(STORAGE_KEY, lang)
  } catch {
    // ignore
  }
}

const en = {
  // Sidebar
  aiFolders: 'AI Folders',
  structureTable: 'Structure Table',
  allAiFolders: 'All AI Folders',
  locations: 'Locations',
  favHome: 'Home',
  favDesktop: 'Desktop',
  favDownloads: 'Downloads',
  favDocuments: 'Documents',
  favDemo: 'Demo',
  evolvingAiFolders: 'Evolving AI folders...',
  buildingAiFolders: 'Building AI folders...',
  analyzingFolder: (dir: string, count: number) => `Analyzing ${dir || 'folders'} (${count})`,

  // Toolbar & Navigation
  aiFolderStructureTitle: 'AI Folder Structure Table',
  back: 'Back',
  forward: 'Forward',
  viewIcons: 'Icons',
  viewList: 'List',
  viewColumns: 'Columns',
  more: 'More',

  // More menu
  evolveNowMenu: 'Evolve AI Folders Now',
  rescanPcMenu: 'Re-analyze PC Folders Now',
  addWatchFolderMenu: 'Add Folder to Auto-Watch',
  addCurrentToTreeMenu: 'Add Current Folder to AI Tree',
  switchToHybridMenu: 'Switch to Hybrid Tree Mode',
  switchToAutoClusterMenu: 'Redesign with Pure AI Auto-Cluster',
  showHiddenFiles: 'Show Hidden Files',
  hideHiddenFiles: 'Hide Hidden Files',
  switchProfileWorkToPersonal: 'Switch Profile (Work → Personal)',
  switchProfilePersonalToWork: 'Switch Profile (Personal → Work)',
  tryDemoMenu: 'Try with Demo File Set',
  settingsMenu: 'Settings (Language · Ollama · Rules)...',

  // Notifications & errors
  errOpenFolder: 'Failed to open folder.',
  errBackendConnect: 'Failed to connect to local backend.',
  errIndexFailed: 'Indexing failed.',
  errTreeFailed: 'Failed to build AI folder tree.',
  errEvolutionFailed: 'Failed to run AI evolution.',
  errDemoFailed: 'Failed to create demo files.',
  errOpenFile: 'Failed to open file.',
  errRevealPath: 'Failed to reveal location.',
  msgIndexed: (n: number) => `Updated AI folder tree (${n} files)`,
  msgTreeRebuilt: (n: number) => `Updated AI folder tree (${n} folders · zero files moved)`,
  msgRescanStarted: 'Re-analyzing PC folders (Downloads · Desktop · Documents) in the background.',
  msgDemoCreated: (n: number) => `Organized ${n} demo files into the AI folder tree (zero files moved)`,
  msgVirtualRenamed: (name: string) => `Renamed virtual folder to '${name}'.`,
  msgWatchFolderAdded: (name: string) => `Added '${name}' to auto-watch and started background analysis.`,
  msgSettingsSaved: 'Settings saved.',

  // Folder picker
  scanPickerTitle: 'Select a folder to add to AI Virtual Tree (no files moved)',
  parentFolder: 'Parent Folder',
  homeDirectory: 'Home Directory',
  loading: 'Loading...',
  browsingDirs: 'Browsing directories...',
  noSubfolders: 'No subfolders.',
  selectThisFolder: 'Select This Folder',
  errLoadFolder: 'Failed to load folder.',

  // FinderView
  renameLabel: 'Rename:',
  confirm: 'OK',
  cancel: 'Cancel',
  empty: 'Empty',
  open: 'Open',
  actualLocation: 'Reveal File',
  dateModified: 'Modified',
  dateCreated: 'Created',
  location: 'Location',
  aiSummary: 'AI Content Summary',
  colName: 'Name',
  colModified: 'Date Modified',
  colSize: 'Size',
  colKind: 'Kind',
  openWithDefaultApp: 'Open with Default App',
  showInFinder: 'Reveal in OS Explorer',
  rename: 'Rename',
  addToAiTree: 'Add to AI Folder Tree',
  msgRenamed: (name: string) => `Renamed to '${name}'.`,
  errRenameFailed: 'Rename failed.',

  // RAG Search
  ragPlaceholder: 'RAG Search (⌘K)',
  ragAriaLabel: 'RAG Search',
  ragAll: (n: number) => `All (${n})`,
  ragCurrentFolder: 'Current Folder',
  ragIndexing: 'Indexing...',
  ragIndexCurrent: 'Index Current Folder',
  ragPromptHint: 'Ask about your file contents in natural language (Enter)',
  ragSearching: 'Searching local documents & generating RAG answer...',
  ragAnswer: 'RAG Answer',
  ragNoMatches: 'No matching documents found.',
  ragOpenFile: 'Open File',
  ragError: 'RAG search error',
  ragExamplePrompts: [
    'Summarize the AWS security audit findings',
    'Find meeting notes about ASA AWS migration',
    'Summarize the Care-Light AI proposal',
    'Which Exynos Portal deck is the latest version?',
  ],

  // Blueprint / Structure Table
  blueprintSubtitle:
    'Zero files moved on disk — AI groups files scattered anywhere into a virtual folder structure by project and task relevance.',
  modeHybrid: 'Project + Cluster',
  modeAutoCluster: 'Pure AI Auto-Cluster',
  evolveNowBtn: 'Evolve Now',
  addFolderBtn: 'Add Folder',
  copyTableBtn: 'Copy Markdown',
  copiedBtn: 'Copied',
  msgCopiedMd: 'Copied AI Folder Tree Structure Table (Markdown).',
  errCopyFailed: 'Copy failed.',
  cohesionBadge: (pct: number) => `Cohesion ${pct}%`,
  renameVirtualFolderTitle: 'Rename virtual folder',
  save: 'Save',
  evolutionGenLabel: (gen: number) => `AI Auto-Evolution Gen ${gen}`,
  collapse: 'Collapse',
  changesCount: (n: number) => `Changes (${n})`,
  genLabel: (gen: number) => `Gen ${gen}`,
  cohesionWord: 'Cohesion',
  changeRehome: 'Rehomed',
  changeMerge: 'Merged',
  changeSplit: 'Split',
  noAnalyzedFiles: 'No analyzed files yet',
  noAnalyzedFilesDesc:
    'Add a folder from your PC to scan, or try the built-in demo file set to preview the AI folder tree.',
  scanFolderBtn: 'Scan Folder',
  tryDemoBtn: 'Try Demo',
  thProject: 'Project',
  thAiFolderPath: 'AI Folder Path',
  thMethod: 'Method',
  thFiles: 'Files',
  thSize: 'Size',
  thCohesion: 'Cohesion',
  thRationale: 'AI Rationale',
  thBrowse: 'Browse',
  actualPathPrefix: 'Actual path:',
  actualFolderBtn: 'Real Folder',
  sourceLabels: {
    cluster_llm: 'AI Auto-Cluster',
    taxonomy: 'Project Match',
    existing_folder: 'Existing Structure',
    version_history: 'Version History',
    duplicate: 'Duplicate Copy',
    review: 'Review',
    project_root: 'Project',
  } as Record<string, string>,

  // Settings Modal
  settingsTitle: (profile: string) => `Smart Finder Settings (Profile: ${profile})`,
  languageSection: 'Language',
  languageHint: 'Default is English (en). Switch between English and Korean anytime.',
  taxonomySection: (n: number) => `Project Classification Folders (Taxonomy · ${n})`,
  deleteCategoryTitle: 'Remove category',
  keywordsPlaceholder: 'Keywords (comma-separated)',
  newFolderPlaceholder: 'New folder path (e.g. 01. Work/ProjectA/Reports)',
  newKeywordsPlaceholder: 'Keywords (comma-separated: report, design, spec)',
  add: 'Add',
  weightsSection: (sumPct: number) => `Hybrid Scoring Weights (Sum: ${sumPct}%)`,
  resetDefaults: 'Reset Defaults',
  weightContent: 'Content Semantic Similarity',
  weightFilename: 'Filename Similarity',
  weightPath: 'Existing Path Context',
  weightFiletype: 'File Type',
  weightRecency: 'Recency',
  localAiSection: 'Local AI Models & OCR',
  embeddingBackend: 'Embedding Backend',
  embeddingOptAuto: 'Auto (Detect Local Ollama → Builtin Hybrid)',
  embeddingOptBuiltin: 'Builtin (Fast Multilingual 512d Offline)',
  embeddingOptOllama: 'Ollama (BGE-M3 Local / GPU Server)',
  embeddingOptSt: 'Sentence-Transformers (Local Model)',
  llmBackend: 'Local LLM Backend',
  llmOptAuto: 'Auto (Local Ollama → Builtin Labeler)',
  llmOptBuiltin: 'Builtin (Fast Keyphrase Folder Namer)',
  llmOptOllama: 'Ollama (Qwen3 4B/8B)',
  ollamaUrlLabel: 'Ollama Server URL (Local / Tailscale)',
  modelNamesLabel: 'Embedding / LLM Model Names',
  filenameStdLabel:
    'Enable automatic filename standardization hints (inserts date/version only when verified)',
  safetySection: 'Developer PC Safety Guardrails',
  safetyGit: 'Never move files inside .git repositories',
  safetySensitive: 'Exclude .env, private keys (.pem/.key), and certificates from content extraction',
  safetySync: 'Treat OneDrive / Google Drive / Dropbox / iCloud as read-only by default',
  safetyDryRun: 'Default to Dry Run preview before any physical file operation',
  safetyFooter:
    '• External cloud AI APIs disabled by default · Auto-delete permanently disabled · Overwrite forbidden',
  saving: 'Saving...',
  saveSettings: 'Save Settings',
  saveAndResync: 'Save & Re-index',
  sidebarSettings: 'Settings & Tuning',
  settingsPageTitle: 'Settings & Tuning',
  tabFoldersAudit: 'Folders & File Audit',
  tabTuning: 'AI & Clustering Tuning',
  tabTaxonomy: 'Project Folders',
  tabGeneralAi: 'General · Models · Safety',
  auditSubtitle:
    'Compare actual files found on disk against Smart Finder indexed files per watched root folder.',
  auditRefreshBtn: 'Recheck Counts',
  auditChecking: 'Checking disk vs Smart Finder...',
  auditTotalDb: 'Indexed in DB',
  auditTotalTree: 'In AI Virtual Tree',
  auditCapLabel: 'Indexing Limit',
  auditBlockedLabel: 'Permission Blocked',
  auditColRoot: 'Watched Root Folder',
  auditColDiskTop: 'Finder Top Items',
  auditColDiskIndexable: 'Disk Indexable',
  auditColIndexed: 'Smart Finder (DB / Tree)',
  auditColGit: 'Git Projects',
  auditColStatus: 'Status',
  auditStatusOk: 'Matched',
  auditStatusSync: 'Sync Needed',
  auditStatusCap: 'Cap Reached',
  auditStatusBlocked: 'macOS Permission Needed',
  auditStatusMissing: 'Missing',
  auditPermissionBanner:
    'macOS blocked access to one or more protected folders (Downloads / Desktop / Documents). Grant Files & Folders (or Full Disk Access) to Smart Finder in macOS System Settings, then click Save & Re-index.',
  openMacPrivacyBtn: 'Open macOS Privacy Settings',
  removeRootTitle: 'Remove from watched folders',
  tuningMaxFiles: 'Max Indexed Files Cap',
  tuningMaxFilesHint: 'Upper limit of files indexed into the AI Virtual Tree (BFS prioritizes top-level items first).',
  tuningAutoThreshold: 'Auto-Classification Threshold',
  tuningAutoThresholdHint: 'Lower values assign more files to 01~04 Project Folders; higher values move uncertain items to Auto Clusters / Review.',
  tuningGranularity: 'Auto-Cluster Granularity (05. Auto Clusters)',
  tuningCompact: 'Compact (Fewer, larger folders)',
  tuningBalanced: 'Balanced',
  tuningDetailed: 'Detailed (More topic folders)',
  tuningMinCluster: 'Minimum Files per Auto-Cluster',
  tuningMinClusterHint: 'Prevents noisy 1–2 file auto folders.',
  tuningGroupGit: 'Group Git repositories (.git) as single Project Folders (do not unpack source files)',
  tuningLargeMb: 'Large File Metadata-Only Threshold (MB)',
  tuningEvoInterval: 'Background Auto-Evolution Interval',
  tuningEvoManual: 'Manual Only (Off)',
  tuningEvoMins: (m: number) => `Every ${m} min`,
  profileSection: 'Active Profile (Separate SQLite Indexes)',
  profileWork: 'Work Profile',
  profilePersonal: 'Personal Profile',
}

const ko: typeof en = {
  // Sidebar
  aiFolders: 'AI 폴더',
  structureTable: '구조표',
  allAiFolders: '전체 AI 폴더',
  locations: '위치',
  favHome: '홈',
  favDesktop: '데스크탑',
  favDownloads: '다운로드',
  favDocuments: '문서',
  favDemo: '데모',
  evolvingAiFolders: 'AI 폴더 진화 중...',
  buildingAiFolders: 'AI 폴더 구성 중...',
  analyzingFolder: (dir: string, count: number) => `${dir || '폴더'} 분석 중 (${count})`,

  // Toolbar & Navigation
  aiFolderStructureTitle: 'AI 폴더 구조표',
  back: '뒤로',
  forward: '앞으로',
  viewIcons: '아이콘 보기',
  viewList: '목록 보기',
  viewColumns: '컬럼 보기',
  more: '더보기',

  // More menu
  evolveNowMenu: 'AI 폴더 지금 진화시키기',
  rescanPcMenu: '지금 내 PC 폴더 전체 재분석',
  addWatchFolderMenu: '폴더 추가해서 자동 감시',
  addCurrentToTreeMenu: '현재 폴더 AI 트리에 추가',
  switchToHybridMenu: 'Hybrid 트리 모드로 전환',
  switchToAutoClusterMenu: '순수 AI 자율 군집으로 재설계',
  showHiddenFiles: '숨김 파일 보기',
  hideHiddenFiles: '숨김 파일 가리기',
  switchProfileWorkToPersonal: '프로필 전환 (회사 → 개인)',
  switchProfilePersonalToWork: '프로필 전환 (개인 → 회사)',
  tryDemoMenu: '데모 파일셋으로 체험',
  settingsMenu: '설정 (언어 · Ollama · 분류 규칙)...',

  // Notifications & errors
  errOpenFolder: '폴더를 열 수 없습니다.',
  errBackendConnect: '백엔드 연결 실패',
  errIndexFailed: '인덱싱 실패',
  errTreeFailed: '트리 생성 실패',
  errEvolutionFailed: 'AI 진화 실행 실패',
  errDemoFailed: '데모 생성 실패',
  errOpenFile: '파일 열기 실패',
  errRevealPath: '위치 열기 실패',
  msgIndexed: (n: number) => `AI 폴더 트리 반영 완료 (${n}개 파일)`,
  msgTreeRebuilt: (n: number) => `AI 폴더 트리 갱신 완료 (${n}개 폴더 · 원본 이동 없음)`,
  msgRescanStarted: '내 PC 폴더(다운로드·데스크탑·문서)를 백그라운드에서 다시 분석합니다.',
  msgDemoCreated: (n: number) => `데모 파일 ${n}개를 AI 폴더 트리에 정리했습니다 (원본 무이동)`,
  msgVirtualRenamed: (name: string) => `가상 폴더명을 '${name}'(으)로 변경했습니다.`,
  msgWatchFolderAdded: (name: string) =>
    `'${name}' 폴더를 자동 감시에 추가하고 백그라운드 분석을 시작했습니다.`,
  msgSettingsSaved: '설정이 저장되었습니다.',

  // Folder picker
  scanPickerTitle: 'AI 가상 폴더 트리에 추가할 폴더 선택 (원본 파일 이동 없음)',
  parentFolder: '상위 폴더',
  homeDirectory: '홈 디렉토리',
  loading: '불러오는 중...',
  browsingDirs: '디렉토리 탐색 중...',
  noSubfolders: '하위 폴더가 없습니다.',
  selectThisFolder: '이 폴더 선택',
  errLoadFolder: '폴더를 불러올 수 없습니다.',

  // FinderView
  renameLabel: '이름 변경:',
  confirm: '확인',
  cancel: '취소',
  empty: '비어 있음',
  open: '열기',
  actualLocation: '실제 위치',
  dateModified: '수정일',
  dateCreated: '생성일',
  location: '위치',
  aiSummary: 'AI 내용 요약',
  colName: '이름',
  colModified: '수정일',
  colSize: '크기',
  colKind: '종류',
  openWithDefaultApp: '기본 앱으로 열기',
  showInFinder: 'Finder에서 보기',
  rename: '이름 변경',
  addToAiTree: 'AI 폴더 트리에 추가',
  msgRenamed: (name: string) => `이름을 '${name}'(으)로 변경했습니다.`,
  errRenameFailed: '이름 변경 실패',

  // RAG Search
  ragPlaceholder: 'RAG 검색 (⌘K)',
  ragAriaLabel: 'RAG 검색',
  ragAll: (n: number) => `전체 (${n})`,
  ragCurrentFolder: '현재 폴더',
  ragIndexing: '인덱싱 중...',
  ragIndexCurrent: '현재 폴더 인덱싱',
  ragPromptHint: '파일 내용을 자연어로 물어보세요 (Enter)',
  ragSearching: '로컬 문서 검색 및 RAG 답변 생성 중...',
  ragAnswer: 'RAG 답변',
  ragNoMatches: '일치하는 문서가 없습니다.',
  ragOpenFile: '파일 열기',
  ragError: 'RAG 검색 오류',
  ragExamplePrompts: [
    '삼성 보안팀 AWS 점검 내용 요약해줘',
    'ASA AWS 이관 회의록 찾아줘',
    '와이온랩 학교폭력 예방 제안서 요약',
    'Exynos 포털 최신 버전 알려줘',
  ],

  // Blueprint / Structure Table
  blueprintSubtitle:
    '원본 파일은 옮기지 않고, 아무 데나 둔 파일들을 AI가 프로젝트·작업 연관성으로 묶어 만든 가상 폴더 구조입니다.',
  modeHybrid: '프로젝트 + 군집',
  modeAutoCluster: '순수 AI 자율 군집',
  evolveNowBtn: '지금 진화',
  addFolderBtn: '폴더 추가',
  copyTableBtn: '구조표 복사',
  copiedBtn: '복사됨',
  msgCopiedMd: 'AI 폴더 트리 구조표(Markdown)를 복사했습니다.',
  errCopyFailed: '복사 실패',
  cohesionBadge: (pct: number) => `연관성 ${pct}%`,
  renameVirtualFolderTitle: '가상 폴더명 변경',
  save: '저장',
  evolutionGenLabel: (gen: number) => `AI 자동 진화 ${gen}세대`,
  collapse: '접기',
  changesCount: (n: number) => `변경 내역 (${n}건)`,
  genLabel: (gen: number) => `${gen}세대`,
  cohesionWord: '응집도',
  changeRehome: '재배치',
  changeMerge: '폴더 병합',
  changeSplit: '폴더 분화',
  noAnalyzedFiles: '아직 분석된 파일이 없습니다',
  noAnalyzedFilesDesc:
    '내 PC 폴더를 추가 스캔하거나 데모 파일로 AI 폴더 트리를 바로 만들어 보세요.',
  scanFolderBtn: '폴더 스캔',
  tryDemoBtn: '데모로 체험하기',
  thProject: '프로젝트',
  thAiFolderPath: 'AI 폴더 경로',
  thMethod: '방식',
  thFiles: '파일 수',
  thSize: '용량',
  thCohesion: '작업 연관성',
  thRationale: 'AI 설계 근거',
  thBrowse: '탐색',
  actualPathPrefix: '실제 위치:',
  actualFolderBtn: '실제 폴더',
  sourceLabels: {
    cluster_llm: 'AI 자율 군집',
    taxonomy: '프로젝트 연관',
    existing_folder: '기존 구조',
    version_history: '버전 이력',
    duplicate: '중복 사본',
    review: '검토',
    project_root: '프로젝트',
  } as Record<string, string>,

  // Settings Modal
  settingsTitle: (profile: string) => `Smart Finder 설정 (프로필: ${profile})`,
  languageSection: '언어 (Language)',
  languageHint: '기본값은 영어(en)이며, 언제든 한국어(ko)로 전환할 수 있습니다.',
  taxonomySection: (n: number) => `내 프로젝트 분류 폴더 (Taxonomy · ${n}개)`,
  deleteCategoryTitle: '카테고리 삭제',
  keywordsPlaceholder: '키워드 (쉼표 구분)',
  newFolderPlaceholder: '새 폴더 경로 (예: 01. ThunderSoft/Samsung/NewProj)',
  newKeywordsPlaceholder: '키워드 (쉼표 구분: exynos, npu, 보고서)',
  add: '추가',
  weightsSection: (sumPct: number) => `Hybrid Scoring 분류 가중치 (정규화 합계: ${sumPct}%)`,
  resetDefaults: '기본값 초기화',
  weightContent: '본문 의미 유사도',
  weightFilename: '파일명 유사도',
  weightPath: '기존 경로 연관성',
  weightFiletype: '파일 형식',
  weightRecency: '시간 연관성',
  localAiSection: '로컬 AI 모델 & OCR 설정',
  embeddingBackend: '임베딩 백엔드',
  embeddingOptAuto: 'Auto (로컬 Ollama 감지 → 내장 하이브리드)',
  embeddingOptBuiltin: 'Builtin (초고속 다국어 512d 오프라인)',
  embeddingOptOllama: 'Ollama (BGE-M3 등 로컬/GPU 서버)',
  embeddingOptSt: 'Sentence-Transformers (로컬 모델)',
  llmBackend: 'Local LLM 백엔드',
  llmOptAuto: 'Auto (로컬 Ollama → 내장 라벨러)',
  llmOptBuiltin: 'Builtin (초고속 키워드 폴더명 생성)',
  llmOptOllama: 'Ollama (Qwen3 4B/8B)',
  ollamaUrlLabel: 'Ollama 서버 주소 (로컬/Tailscale)',
  modelNamesLabel: '임베딩 / LLM 모델명',
  filenameStdLabel: '파일명 자동 표준화 추천을 기본 활성화 (날짜·버전 근거가 확인될 때만 삽입)',
  safetySection: '개발자 PC 안전장치 정책',
  safetyGit: '.git 포함 프로젝트 내부 파일 이동 금지',
  safetySensitive: '.env, 인증키(.pem/.key), 인증서 내용 분석 제외',
  safetySync: 'OneDrive / Google Drive / Dropbox / iCloud 기본 읽기 전용',
  safetyDryRun: '최초 실행 시 Dry Run 미리보기 기본 적용',
  safetyFooter:
    '• 외부 AI API 호출 기본 비활성화 · 원본 자동 삭제 영구 금지 · 파일 덮어쓰기 금지',
  saving: '저장 중...',
  saveSettings: '설정 저장',
  saveAndResync: '저장 후 재인덱싱',
  sidebarSettings: '설정 · 튜닝',
  settingsPageTitle: '설정 및 튜닝',
  tabFoldersAudit: '감시 폴더 · 파일 수 대조',
  tabTuning: 'AI · 군집 튜닝',
  tabTaxonomy: '프로젝트 폴더 규칙',
  tabGeneralAi: '일반 · 모델 · 보안',
  auditSubtitle:
    '감시 중인 실제 루트 폴더의 디스크 파일 수와 Smart Finder에 인덱싱된 파일 수가 일치하는지 실시간으로 검증합니다.',
  auditRefreshBtn: '파일 수 다시 대조',
  auditChecking: '실제 디스크와 Smart Finder 대조 중...',
  auditTotalDb: 'DB 인덱싱 파일',
  auditTotalTree: 'AI 가상 폴더 반영',
  auditCapLabel: '인덱싱 상한',
  auditBlockedLabel: '권한 차단 폴더',
  auditColRoot: '감시 루트 폴더',
  auditColDiskTop: 'Finder 최상위',
  auditColDiskIndexable: '디스크 분석 대상',
  auditColIndexed: 'Smart Finder (DB / 트리)',
  auditColGit: 'Git 프로젝트',
  auditColStatus: '일치 상태',
  auditStatusOk: '일치',
  auditStatusSync: '재스캔 필요',
  auditStatusCap: '상한 도달',
  auditStatusBlocked: 'macOS 권한 필요',
  auditStatusMissing: '폴더 없음',
  auditPermissionBanner:
    'macOS 개인정보 보호(TCC)가 Downloads / Desktop / Documents 접근을 막고 있어 실제 파일이 스캔되지 못했습니다. macOS 시스템 설정에서 Smart Finder에 파일 및 폴더(또는 전체 디스크 접근) 권한을 허용한 뒤 [저장 후 재인덱싱]을 눌러주세요.',
  openMacPrivacyBtn: 'macOS 개인정보 설정 열기',
  removeRootTitle: '감시 폴더 목록에서 제거',
  tuningMaxFiles: '최대 인덱싱 파일 상한',
  tuningMaxFilesHint: 'AI 가상 폴더 트리에 반영할 최대 항목 수입니다 (BFS 방식으로 최상위 파일부터 우선 수집).',
  tuningAutoThreshold: '자동 분류 기준 점수',
  tuningAutoThresholdHint: '낮출수록 01~04 프로젝트 폴더에 더 많이 분류되고, 높일수록 Auto Clusters / Review로 보냅니다.',
  tuningGranularity: '자동 군집 세분화 정도 (05. Auto Clusters)',
  tuningCompact: '통합형 (폴더 수 적게, 넓게 묶음)',
  tuningBalanced: '균형형 (권장)',
  tuningDetailed: '세분형 (주제별 폴더 더 많이 생성)',
  tuningMinCluster: '자동 군집 최소 파일 수',
  tuningMinClusterHint: '1~2개짜리 자잘한 Auto Cluster 폴더가 난립하는 것을 막습니다.',
  tuningGroupGit: 'Git 저장소(.git)를 개별 소스파일로 풀지 않고 단일 프로젝트 폴더로 묶어서 관리',
  tuningLargeMb: '대용량 메타데이터 전용 전환 기준 (MB)',
  tuningEvoInterval: '백그라운드 자동 진화 주기',
  tuningEvoManual: '수동 실행만 (자동 끔)',
  tuningEvoMins: (m: number) => `${m}분마다 자동 진화`,
  profileSection: '활성 프로필 (인덱스 완전 분리)',
  profileWork: '회사 (Work)',
  profilePersonal: '개인 (Personal)',
}

export type Translations = typeof en

interface I18nContextValue {
  lang: AppLanguage
  setLang: (lang: AppLanguage) => void
  t: Translations
}

const I18nContext = createContext<I18nContextValue>({
  lang: 'en',
  setLang: () => {},
  t: en,
})

export function I18nProvider({ children }: { children: ReactNode }) {
  const [lang, setLangState] = useState<AppLanguage>(() => loadStoredLanguage())

  const setLang = (next: AppLanguage) => {
    setLangState(next)
    saveStoredLanguage(next)
  }

  useEffect(() => {
    document.documentElement.lang = lang
  }, [lang])

  const t = lang === 'ko' ? ko : en

  return <I18nContext.Provider value={{ lang, setLang, t }}>{children}</I18nContext.Provider>
}

export function useI18n() {
  return useContext(I18nContext)
}
